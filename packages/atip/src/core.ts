/**
 * The transport-free core (ATIP-0024 1.1): `handle({operation, arguments})` resolves the operation in the catalog of a
 * binding, validates the input document against the derived `Input`, the constraints and the validators, reserves an
 * idempotency key, runs the handler, and answers one envelope or a stream of lines ending in one. Preview and commit
 * (ATIP-0041 1), paging and field selection (ATIP-0028 to ATIP-0032), accepted work and monitors (ATIP-0044 1), steps and hints (ATIP-0021) are built here, so every
 * binding answers the same envelope; a binding adds only its framing.
 */
import { Cause, Effect, Exit, Option } from "effect";
import {
  type Catalog,
  type CatalogOperation,
  expectedAt,
  impliedCodes,
  search,
  withoutPlanDigest,
} from "./catalog.ts";
import {
  conditionOf,
  type FailureDetails,
  type RegistryEntry,
  type Step,
  ToolFailure,
  UndeclaredFailure,
} from "./codes.ts";
import {
  type FieldsDeclaration,
  type IncludedRelation,
  project,
  refName,
  type Selection,
  selectable,
  selectionPlan,
} from "./fields.ts";
import { fingerprintOf, planPayload, samePayload } from "./idempotency.ts";
import { propertySchema, valueSchema } from "./input.ts";
import {
  isJson,
  isJsonObject,
  type Json,
  type JsonObject,
  omitKeys,
  pointer,
  sortedJson,
} from "./json.ts";
import {
  Answer,
  type AnswerExtras,
  type AnyOperation,
  type DestructiveHandler,
  type ContextRequest,
  type Handler,
  ID_PATTERN,
  type OperationContext,
  type Plan,
  type Reconciliation,
  splitId,
} from "./operation.ts";
import { planDigest, sha256Hex } from "./plan.ts";
import type { PlanStore } from "./plan-memory.ts";
import { limitFailure, maxLimitProblems, queryProblems, relationSelectable } from "./query.ts";
import { violation, type Violation } from "./schema-check.ts";
import { decodeInput } from "./schemas.ts";
import { suggest } from "./suggest.ts";
import { isValidStreamEventId } from "./wire/index.ts";

export const CONTRACT = "atip/2";
export const CONTRACT_VERSION = "2.0";

/** A request on any binding (core 1.3): an operation id and its input document. */
export interface Request {
  readonly operation: string;
  readonly arguments?: unknown;
}

/** What a binding tells the core about a request besides the request. */
export interface RequestContext {
  /** The authenticated caller: idempotency keys are scoped to it (ATIP-0007 2.1). */
  readonly caller?: string;
  /**
   * The party that reads the answers, as the embedder names it (ATIP-0041 1.6): finer than `caller`, and never taken
   * from the request, its `_meta` included, or from a credential. Without it no plan is remembered.
   */
  readonly session?: string;
  /** Where this request's plans are noted, when not in the tool's store: `runCli` gives the files of `planMemory.directory`. */
  readonly plans?: PlanStore;
  /**
   * An identity of this one call that the embedder knows is never used again (not one of a turn or a conversation), for
   * an MCP server that gives idempotency keys (ATIP-0043 1 step 9): a call delivered twice then runs once. Without it
   * every request gets a fresh key.
   */
  readonly callIdentity?: string;
  /** The byte length of the raw input document, checked against `input.maxBytes` (ATIP-0019 6.1). */
  readonly bytes?: number;
  /** Arguments a binding filled from its own sources (a CLI `cli.env`): given, though the caller did not write them. */
  readonly filled?: ReadonlyArray<string>;
  /** Receives what a handler reports while it waits on accepted work (`OperationContext.progress`). */
  readonly progress?: (message: string) => void;
  /**
   * Receives what the answer does not say: the value a handler, a `context` resolver or `authorize` threw, or the timeout
   * of `authorize`; and an `UndeclaredFailure` when a handler, `context` resolver, `plan`, `commit` or reconciler fails
   * with a code its operation does not declare, or returns `INTERNAL`. The answer says `INTERNAL` and nothing more (after
   * a reconciler, the operation's `REQUIRED` code), so a binding that logs defects takes the value from here. A throw of
   * this function is dropped; without this function, or when it throws, the message of an `UndeclaredFailure` is written
   * on `console.error`. The `cause` of an `UndeclaredFailure` is the raw failure: written as it is to a log or a trace, it
   * can carry a person's text or a secret, so log `operation`, `code` and `requestId`.
   */
  readonly defect?: (error: unknown) => void;
}

/** `RequestContext` with what only `fetchHandler` has to tell: no other binding and no caller of `handle` names a request. */
export interface HostContext extends RequestContext {
  /** The request's `x-request-id` as `requestMeta` gave it, for an `UndeclaredFailure`. */
  readonly requestId?: string;
  /**
   * The connection's party is known and its server does not show it `planDigest`, for the operations that remember plans
   * (ATIP-0041 1.7).
   */
  readonly planDigestHidden?: boolean;
}

/** The envelope (ATIP-0001 1). */
export type Envelope = JsonObject;

/** The answer of `handle`: one envelope, or a stream of lines (ATIP-0045 1) whose last line holds the envelope. */
export type Answer_ =
  | { readonly kind: "envelope"; readonly envelope: Envelope }
  | { readonly kind: "stream"; readonly lines: AsyncIterable<JsonObject> };

/**
 * The row a store keeps for one key (ATIP-0043 1). `scope` is the key in its scope (tool, operation, caller, key: step 1),
 * `fingerprint` the payload the key is bound to (the text of the document sent, not of its decoded values), `state` where
 * its first request is, and `answer` the envelope of a settled key, kept whole: it holds `unchanged: true` beside the
 * envelope when the operation found its work done already, which a batch reports and `handle` leaves out. A released
 * key has no row.
 *
 * - `in-flight`: the first request runs; a repeat waits for it.
 * - `settled`: the request answered; a repeat gets `answer` (step 3).
 * - `unknown`: the request broke after its work may have started (step 5), or its code failed with a code the operation
 *   does not declare; the key stays reserved, and a repeat reconciles or is refused.
 */
export interface IdempotencyRow {
  readonly scope: string;
  readonly fingerprint: string;
  readonly state: "in-flight" | "settled" | "unknown";
  readonly answer?: Envelope;
}

/** What a request that found its key held learns once the key's request leaves `in-flight`. */
export type HeldOutcome =
  | { readonly state: "settled"; readonly answer: Envelope }
  | { readonly state: "released" }
  | { readonly state: "unknown" };

/**
 * Where idempotency keys are kept (ATIP-0043 1), one `IdempotencyRow` per key. A request reserves its key, runs, then
 * finishes it one of three ways: `settle` (a terminal answer), `release` (a refusal: nothing happened, ATIP-0008 2) or
 * `markUnknown` (it broke after its work may have started, or a claim of an unknown key learned no more). Every way out
 * of `in-flight` gives the requests waiting on the key their `HeldOutcome`: none waits forever. A repeat of an `unknown`
 * key `claim`s it back to `in-flight` before it reconciles or runs the work again, so that one repeat does so at a time,
 * and the others wait on it as on any key in flight. A store shared by processes keeps the rows where all of them see them, reserves and claims
 * atomically (a unique row per `scope`), and lets a waiter learn the outcome by watching the row; it takes a row whose
 * process died in flight for `unknown`, since that request's work may have started. What a method throws goes to the
 * `defect` hook, and the caller gets `INTERNAL` without its text.
 */
export interface IdempotencyStore {
  /**
   * Reserves `scope` for `fingerprint` atomically (step 2): `reserved` when no row holds it (a new `in-flight` row),
   * otherwise the fingerprint of the row and its outcome, pending while it is `in-flight`.
   */
  reserve(
    scope: string,
    fingerprint: string,
  ): Promise<
    | { readonly kind: "reserved" }
    | {
        readonly kind: "held";
        readonly fingerprint: string;
        readonly outcome: Promise<HeldOutcome>;
      }
  >;
  /**
   * Turns the `unknown` row of `scope` back to `in-flight` for the caller, atomically: `true` for exactly one caller,
   * which then reconciles or runs the work again and finishes the row; `false` when the row is not `unknown` (another
   * caller claimed it).
   */
  claim(scope: string): Promise<boolean>;
  /** The row of `scope` becomes `settled` with `answer`. */
  settle(scope: string, answer: Envelope): Promise<void>;
  /** The row of `scope` goes: its request refused, so nothing happened. */
  release(scope: string): Promise<void>;
  /**
   * The row of `scope` becomes `unknown`: its request broke after its work may have started, or a claim found no more. Only an
   * `in-flight` row changes: a `settle` that threw may still have stored its answer, which this must keep.
   */
  markUnknown(scope: string): Promise<void>;
}

/** An `IdempotencyStore` in memory, for one process; keys are kept until the process ends. */
export const memoryIdempotencyStore = (): IdempotencyStore => {
  interface Kept {
    readonly row: IdempotencyRow;
    readonly outcome: Promise<HeldOutcome>;
    readonly resolve: (outcome: HeldOutcome) => void;
  }
  const kept = new Map<string, Kept>();
  const inFlight = (row: IdempotencyRow): Kept => {
    const { promise, resolve } = Promise.withResolvers<HeldOutcome>();
    return { row: { ...row, state: "in-flight" }, outcome: promise, resolve };
  };
  /** The row of `scope` leaves `in-flight`: its waiters learn `outcome`, and later repeats at once. */
  const finish = (scope: string, outcome: HeldOutcome): void => {
    const found = kept.get(scope);
    if (found === undefined) return;
    found.resolve(outcome);
    if (outcome.state === "released") kept.delete(scope);
    else {
      const row: IdempotencyRow = {
        ...found.row,
        state: outcome.state,
        ...(outcome.state === "settled" ? { answer: outcome.answer } : {}),
      };
      kept.set(scope, { row, outcome: Promise.resolve(outcome), resolve: found.resolve });
    }
  };
  return {
    reserve: async (scope, fingerprint) => {
      const found = kept.get(scope);
      if (found !== undefined)
        return { kind: "held", fingerprint: found.row.fingerprint, outcome: found.outcome };
      kept.set(scope, inFlight({ scope, fingerprint, state: "in-flight" }));
      return { kind: "reserved" };
    },
    claim: async (scope) => {
      const found = kept.get(scope);
      if (found?.row.state !== "unknown") return false;
      kept.set(scope, inFlight(found.row));
      return true;
    },
    settle: async (scope, answer) => finish(scope, { state: "settled", answer }),
    release: async (scope) => finish(scope, { state: "released" }),
    markUnknown: async (scope) => {
      if (kept.get(scope)?.row.state === "in-flight") finish(scope, { state: "unknown" });
    },
  };
};

/**
 * What `authorize` is asked, once the input document passed validation and before any code of the operation runs: the
 * request of the operation's `context` resolver plus the validated arguments.
 */
export interface AuthorizeRequest extends ContextRequest {
  /** The handler's arguments: the input schema's decoded document with its defaults filled, not the document as given (`request`). */
  readonly arguments: Readonly<Record<string, unknown>>;
}

/** What `authorize` answers: `undefined` to proceed, or the failure that refuses the request (a defined error's `make(...)`). */
export type AuthorizeAnswer = ToolFailure | undefined;

/** A tool's `authorize` hook with its timeout (ms; none when omitted) and whether the discovery builtins are passed to it. */
export interface Authorization {
  readonly check: (request: AuthorizeRequest) => AuthorizeAnswer | Promise<AuthorizeAnswer>;
  readonly timeout?: number;
  readonly discovery: boolean;
}

/** The core of one tool: its CLI catalog, the registries and the stores it needs. */
export interface Core {
  readonly catalog: Catalog;
  readonly registry: ReadonlyMap<string, RegistryEntry>;
  readonly idempotency?: IdempotencyStore;
  readonly authorization?: Authorization;
  /** Where plans are noted (ATIP-0041 1.6), of a tool with an operation that declares `planMemory`. */
  readonly plans?: PlanStore;
}

// ---------------------------------------------------------------------------------------------------- envelopes

const baseMeta = (
  catalog: Catalog,
  operation: string | undefined,
  schemaVersion: string,
): JsonObject => ({
  ...(operation === undefined ? {} : { operation }),
  contract: CONTRACT,
  contractVersion: catalog.contractVersion,
  schemaVersion,
  tool: catalog.tool,
  toolVersion: catalog.toolVersion,
});

/** A failure the core or a binding raises: a registered code and its details, outside any handler. */
export const failureOf = <Code extends string>(
  code: Code,
  details: FailureDetails,
): ToolFailure<Code> => new ToolFailure({ code, details });

/**
 * The `error` object of a failure (ATIP-0002 1): `refused` and `retryable` from the registry, `reason` only when
 * registered, `retryAfter` only on a retryable code.
 */
const errorObject = (core: Core, failure: ToolFailure): JsonObject => {
  const entry = core.registry.get(failure.code) ?? (core.registry.get("INTERNAL") as RegistryEntry);
  const details = failure.details;
  const registered = (reason: string | undefined) =>
    reason !== undefined && (entry.reasons ?? []).some((row) => row.reason === reason)
      ? reason
      : undefined;
  const reason = registered(details.reason);
  return {
    code: entry.code,
    ...(reason === undefined ? {} : { reason }),
    message: details.message,
    retryable: entry.retryable,
    ...(entry.retryable && details.retryAfter !== undefined
      ? { retryAfter: details.retryAfter }
      : {}),
    refused: entry.refused,
    ...(details.field === undefined ? {} : { field: details.field }),
    ...(details.expected === undefined || details.expected.length === 0
      ? {}
      : { expected: [...details.expected] }),
    ...(details.received === undefined || details.received === null
      ? {}
      : { received: details.received }),
    ...(details.suggestions === undefined || details.suggestions.length === 0
      ? {}
      : { suggestions: [...details.suggestions] }),
    ...(details.hint === undefined ? {} : { hint: details.hint as unknown as Json }),
    ...(details.details === undefined
      ? {}
      : {
          details: details.details.map((detail) => {
            const own = registered(detail.reason);
            return {
              code: detail.code,
              ...(own === undefined ? {} : { reason: own }),
              message: detail.message,
              ...(detail.field === undefined ? {} : { field: detail.field }),
              ...(detail.hint === undefined ? {} : { hint: detail.hint as unknown as Json }),
              ...(detail.expected === undefined || detail.expected.length === 0
                ? {}
                : { expected: [...detail.expected] }),
              ...(detail.received === undefined ? {} : { received: detail.received }),
              ...(detail.suggestions === undefined || detail.suggestions.length === 0
                ? {}
                : { suggestions: [...detail.suggestions] }),
              ...detail.extensions,
            };
          }),
        }),
    ...details.extensions,
  };
};

/** A failure envelope (ATIP-0001 1.1): a refusal carries no `data` and no `meta.work` (ATIP-0002 1.3, ATIP-0044 1.3). */
export const failureEnvelope = (
  core: Core,
  operation: string | undefined,
  schemaVersion: string,
  failure: ToolFailure,
  extra: { readonly next?: ReadonlyArray<Step>; readonly output?: string } = {},
): Envelope => {
  const error = errorObject(core, failure);
  const refused = error["refused"] === true;
  const details = failure.details;
  const next = [...(extra.next ?? []), ...(details.next ?? [])];
  const envelope: Envelope = {
    ok: false,
    error,
    ...(refused || details.data === undefined ? {} : { data: details.data as Json }),
    meta: {
      ...baseMeta(core.catalog, operation, schemaVersion),
      ...(refused || details.data === undefined || extra.output === undefined
        ? {}
        : { output: extra.output }),
      ...(refused || details.work === undefined ? {} : { work: details.work as unknown as Json }),
      ...(details.warnings === undefined || details.warnings.length === 0
        ? {}
        : { warnings: details.warnings as unknown as Json }),
      ...(next.length === 0 ? {} : { next: next as unknown as Json }),
    },
  };
  return envelope;
};

// ---------------------------------------------------------------------------------------------------- resolving

/** One envelope as the answer of `handle`. */
const single = (envelope: Envelope): Answer_ => ({ kind: "envelope", envelope });

/** `envelope` with `meta.context` (ATIP-0001 1.6) when the operation's resolver gave one. */
const withContext = (envelope: Envelope, context: JsonObject | undefined): Envelope =>
  context === undefined
    ? envelope
    : { ...envelope, meta: { ...(envelope["meta"] as JsonObject), context } };

/**
 * The failure of a request that names no operation of the catalog (ATIP-0018 1.2): nothing or a collection is
 * `OPERATION_REQUIRED`, anything else `OPERATION_NOT_FOUND`; `expected` lists the ids valid where it stopped.
 */
export const unresolved = (core: Core, catalog: Catalog, id: string): Envelope => {
  if (id === "")
    return failureEnvelope(
      core,
      undefined,
      "1.0",
      failureOf("OPERATION_REQUIRED", {
        message: "no operation was named",
        expected: expectedAt(catalog),
        hint: { text: "pick one of the operations or collections" },
      }),
    );
  if (catalog.collections.has(id))
    return failureEnvelope(
      core,
      id,
      "1.0",
      failureOf("OPERATION_REQUIRED", {
        message: "this is a collection, not an operation",
        expected: expectedAt(catalog, id),
        hint: { text: "pick one of the operations of the collection" },
      }),
    );
  const collection = splitId(id).collection;
  const known = collection !== undefined && catalog.collections.has(collection);
  const expected = expectedAt(catalog, known ? id : undefined);
  return failureEnvelope(
    core,
    undefined,
    "1.0",
    failureOf("OPERATION_NOT_FOUND", {
      message: known
        ? "no operation of the collection has this id"
        : "no operation or collection has this id",
      expected,
      suggestions: suggest(id, expected),
      hint: known
        ? {
            text: "the schema operation lists the operations of the collection",
            operation: "schema",
            arguments: { collection: collection as string },
          }
        : { text: "the schema operation lists the operations", operation: "schema", arguments: {} },
    }),
  );
};

// ---------------------------------------------------------------------------------------------------- validating

/** A document that passed steps 1-3 of ATIP-0024 1.1. */
export interface Validated {
  /** The handler's arguments: the input schema's decoded document, with its defaults. */
  readonly values: unknown;
  /** The arguments as given (no defaults): what a step that repeats the request carries. */
  readonly echo: JsonObject;
  /** The idempotency key an MCP server gave this request (ATIP-0043 1 step 9): no argument of it, so no step repeats it. */
  readonly key?: string;
}

const outputsOf = (operation: CatalogOperation): ReadonlyArray<JsonObject> =>
  operation.document["outputs"] as ReadonlyArray<JsonObject>;

/** The version of the output a request answers with (ATIP-0001 1.7): the batch output's, else the first other one's. */
export const schemaVersionOf = (operation: CatalogOperation, batch = false): string => {
  if (operation.version !== undefined) return operation.version;
  const output = outputsOf(operation).find((candidate) => (candidate["batch"] === true) === batch);
  return typeof output?.["schemaVersion"] === "string" ? output["schemaVersion"] : "1.0";
};

/** An argument is given when the document holds it with a value other than its default: `false` for a boolean (ATIP-0019 1.1). */
const given = (document: JsonObject, name: string, defaults: ReadonlyMap<string, Json>): boolean =>
  Object.hasOwn(document, name) &&
  !(
    defaults.has(name) &&
    sortedJson(document[name] as Json) === sortedJson(defaults.get(name) as Json)
  );

/** The first constraint of an operation the explicit arguments break (ATIP-0023 1.1), with the pointer to fix it. */
const constraintFailure = (
  operation: CatalogOperation,
  explicit: JsonObject,
): ToolFailure | undefined => {
  const constraints =
    (operation.document["constraints"] as ReadonlyArray<JsonObject> | undefined) ?? [];
  const names = new Set(operation.arguments.map((argument) => argument.name));
  const defaults = new Map<string, Json>(
    operation.arguments.flatMap((argument): Array<[string, Json]> =>
      argument.valueType === "boolean"
        ? [[argument.name, false]]
        : argument.default === undefined
          ? []
          : [[argument.name, argument.default]],
    ),
  );
  // `commit` requires `planDigest` unless the operation remembers the plan it showed (ATIP-0041 1.3)
  const implied: Array<JsonObject> =
    names.has("commit") && names.has("planDigest")
      ? [
          ...(operation.document["planMemory"] === undefined
            ? [{ rule: "requires", if: { name: "commit" }, require: ["planDigest"] }]
            : []),
          { rule: "requires", if: { name: "planDigest" }, require: ["commit"] },
        ]
      : [];
  for (const constraint of [...constraints, ...implied]) {
    const code = typeof constraint["code"] === "string" ? constraint["code"] : "INPUT_INVALID";
    const refuse = (message: string, field: string) =>
      failureOf(code, {
        message:
          typeof constraint["help"] === "string" ? `${message}: ${constraint["help"]}` : message,
        reason: "CONSTRAINT",
        field: `/${field}`,
      });
    const list = (constraint["names"] as ReadonlyArray<string> | undefined) ?? [];
    const present = list.filter((name) => given(explicit, name, defaults));
    const rule = constraint["rule"];
    if ((rule === "atLeastOne" || rule === "exactlyOne") && present.length === 0)
      return refuse(
        `give ${rule === "atLeastOne" ? "at least" : "exactly"} one of ${list.join(", ")}`,
        list[0] as string,
      );
    if ((rule === "atMostOne" || rule === "exactlyOne") && present.length > 1)
      return refuse(
        `give ${rule === "atMostOne" ? "at most" : "exactly"} one of ${list.join(", ")}`,
        present[1] as string,
      );
    if (rule === "requires" || rule === "forbids") {
      const condition = constraint["if"] as JsonObject;
      const name = condition["name"] as string;
      const values = condition["in"];
      const holds =
        given(explicit, name, defaults) &&
        (!Array.isArray(values) ||
          [explicit[name]]
            .flat()
            .some((value) =>
              values.some((candidate) => sortedJson(candidate) === sortedJson(value)),
            ));
      if (!holds) continue;
      for (const other of constraint[
        rule === "requires" ? "require" : "forbid"
      ] as ReadonlyArray<string>) {
        if (rule === "requires" && !given(explicit, other, defaults))
          return refuse(`${name} requires ${other}`, other);
        if (rule === "forbids" && given(explicit, other, defaults))
          return refuse(`${name} forbids ${other}`, other);
      }
    }
  }
  return undefined;
};

/** The verbs of the actions with `on: "collection"` of a collection (ATIP-0018 1.3 R2). */
const actionVerbs = (catalog: Catalog, collection: string | undefined): ReadonlyArray<string> => {
  const document = collection === undefined ? undefined : catalog.collections.get(collection);
  return ((document?.["operations"] as ReadonlyArray<JsonObject> | undefined) ?? [])
    .filter((entry) => entry["on"] === "collection")
    .map((entry) => splitId(entry["operation"] as string).verb);
};

const ID = new RegExp(ID_PATTERN, "u");

/** Class (b) of ATIP-0024 1.1 step 2: the pattern, dot-segment and R2 rules on `id`, then `parent` (ATIP-0018 1.4, 1.3), on every binding. */
const identifierProblems = (
  catalog: Catalog,
  operation: CatalogOperation,
  document: JsonObject,
): ReadonlyArray<FailureDetails> => {
  const own = splitId(operation.document["operation"] as string).collection;
  const parent =
    own === undefined
      ? undefined
      : (catalog.collections.get(own)?.["parent"] as string | undefined);
  return (
    [
      ["id", own],
      ["parent", parent],
    ] as const
  ).flatMap(([name, scope]) => {
    const value = document[name];
    if (typeof value !== "string") return [];
    const broken = (message: string) => [{ reason: "INVALID_VALUE", message, field: `/${name}` }];
    if (!ID.test(value)) return broken(`${name} must match ${ID_PATTERN}`);
    if (value === "." || value === "..")
      return broken(`${name} is a dot-segment and names no item`);
    if (actionVerbs(catalog, scope).includes(value))
      return broken(`${name} is the verb of an action on ${String(scope)} and names no item`);
    return [];
  });
};

/**
 * The refusal of the first of `paths` that none of `outputs` selects (ATIP-0030 1.1) and no relation of the collection
 * holds (ATIP-0032 2), `expected` their declared paths; `undefined` when every path is selected.
 */
const fieldsFailure = (
  operation: CatalogOperation,
  outputs: ReadonlyArray<JsonObject>,
  paths: ReadonlyArray<string>,
): ToolFailure | undefined => {
  const schemas = operation.schemas["schemas"] as JsonObject;
  const scope = operation.scope;
  const underRelations = (scope?.query.relations ?? []).flatMap((relation) => {
    const member = relation.many === true ? `${relation.name}[]` : relation.name;
    const { fields: _declared, ...open } = relation;
    return relationSelectable(open, scope?.target(relation) ?? {}).map(
      (path) => `${member}.${path}`,
    );
  });
  const unknown = paths.findIndex(
    (path) =>
      !underRelations.includes(path) &&
      !outputs.some((output) =>
        selectable(
          schemas,
          refName(output["schemaRef"] as string),
          output["fields"] as unknown as FieldsDeclaration,
          path,
        ),
      ),
  );
  if (unknown < 0) return undefined;
  return failureOf("INPUT_INVALID", {
    message: "a requested path is no field path of this answer",
    reason: "INVALID_VALUE",
    field: `/fields/${unknown}`,
    expected: [
      ...new Set(
        outputs.flatMap((output) => (output["fields"] as unknown as FieldsDeclaration).paths),
      ),
    ],
  });
};

/** The declared relations of an operation's collection as a selection plan reads them (ATIP-0032 2). */
const relationsOf = (
  operation: CatalogOperation,
  include: Json | undefined,
): ReadonlyArray<IncludedRelation> => {
  const scope = operation.scope;
  if (scope === undefined) return [];
  const options = isJsonObject(include) ? include : {};
  return (scope.query.relations ?? []).map((relation) => {
    const target = scope.target(relation).fields;
    const given = options[relation.name];
    const requested =
      isJsonObject(given) && Array.isArray(given["fields"])
        ? (given["fields"] as ReadonlyArray<string>)
        : undefined;
    const selection = requested ?? relation.fields;
    return {
      name: relation.name,
      many: relation.many === true,
      included: Object.hasOwn(options, relation.name),
      ...(selection === undefined ? {} : { selection }),
      ...(target === undefined ? {} : { target }),
    };
  });
};

/** An argument the operation does not declare (ATIP-0002 1.1): `expected` lists the declared ones, `suggestions` the nearest. */
export const unknownArgument = (
  operation: string,
  declared: ReadonlyArray<string>,
  name: string,
): FailureDetails => ({
  reason: "UNKNOWN_ARGUMENT",
  message: "an argument the operation does not declare",
  field: pointer(name),
  expected: declared,
  suggestions: suggest(name, declared),
  hint: {
    text: "the schema operation lists the arguments",
    operation: "schema",
    arguments: { operation },
  },
});

/**
 * The problems of one class of ATIP-0024 1.1 step 2 as one refusal (ATIP-0002 1.1): a problem that is alone as it is,
 * else the first one's reason, field, `expected` and `suggestions` with every problem in `details`.
 */
const refusalOf = (problems: ReadonlyArray<FailureDetails>): ToolFailure | undefined => {
  const [first] = problems;
  if (first === undefined) return undefined;
  if (problems.length === 1) return failureOf("INPUT_INVALID", first);
  const { hint: _hint, ...top } = first;
  return failureOf("INPUT_INVALID", {
    ...top,
    message: `the request has ${problems.length} problems`,
    details: problems.map(({ hint: _own, ...detail }) => ({ code: "INPUT_INVALID", ...detail })),
  });
};

/**
 * Steps 2 and 3 of ATIP-0024 1.1 for one input document. Step 2 runs its classes in the fixed order of the spec, and the
 * answer is the first class that fails, with every problem of that class (`refusalOf`): (a) `query.limits` on `where` and
 * `include`, which names the first alone; (b) on `id`, then `parent`, the pattern, the dot-segment rule, then R2; (c) the
 * query profile on `where`, `sort`, then `include`; (d) `maxLimit` on `limit`, then on each relation's `limit` in declared
 * order; (e) the `Input` schema: required arguments, unknown keys, then values. Then step 3, the constraints and
 * validators.
 */
export const validate = (
  catalog: Catalog,
  operation: CatalogOperation,
  document: unknown,
  filled: ReadonlyArray<string> = [],
): Validated | ToolFailure => {
  const id = operation.document["operation"] as string;
  if (!isJsonObject(document))
    return failureOf("INPUT_INVALID", {
      message: "the input document is not an object",
      reason: "NOT_OBJECT",
      field: "",
    });
  const scope = operation.scope;
  const early =
    (scope === undefined ? undefined : limitFailure(scope, document)) ??
    refusalOf(identifierProblems(catalog, operation, document)) ??
    (scope === undefined
      ? undefined
      : (refusalOf(queryProblems(scope, document)) ??
        refusalOf(maxLimitProblems(scope, document))));
  if (early !== undefined) return early;
  const args = operation.arguments;
  const names = args.map((argument) => argument.name);
  const problems: Array<FailureDetails> = [];
  for (const argument of args)
    if (argument.required && !Object.hasOwn(document, argument.name))
      problems.push({
        reason: "MISSING_ARGUMENT",
        message: `${argument.name} is required`,
        field: `/${argument.name}`,
        expected: names,
        hint: { text: `give the ${argument.name}` },
      });
  for (const key of Object.keys(document))
    if (!names.includes(key)) problems.push(unknownArgument(id, names, key));
  for (const argument of args) {
    if (!Object.hasOwn(document, argument.name)) continue;
    const value = document[argument.name] as Json;
    // what is wrong is said by the schema's own words and the pointer to the deepest member at fault, never by a piece of the value (ATIP-0006 1.1)
    const invalid = (why: string, field: string) =>
      problems.push({ reason: "INVALID_VALUE", message: `${argument.name} ${why}`, field });
    const broken = (found: Violation, ...base: ReadonlyArray<string>) => {
      const field = pointer(argument.name, ...base, ...found.path);
      // `shown` starts with the member's own punctuation (`.harness`, `[1]`), so it follows the argument's name without a space
      const message = `${argument.name}${found.shown} ${found.why}`;
      if (found.missing)
        problems.push({
          reason: "MISSING_ARGUMENT",
          message,
          field,
          hint: { text: `give ${found.path.at(-1) as string}` },
        });
      else problems.push({ reason: "INVALID_VALUE", message, field });
    };
    if (argument.repeatable) {
      if (!Array.isArray(value)) invalid("must be a list", `/${argument.name}`);
      else if (value.length === 0 && argument.required)
        invalid("must be a non-empty list", `/${argument.name}`);
      else
        for (const [index, element] of value.entries()) {
          const found = violation(element, valueSchema(argument));
          if (found !== undefined) {
            broken(found, String(index));
            break;
          }
        }
    } else {
      if (value === null) invalid("must not be null", `/${argument.name}`);
      else {
        const found = violation(value, propertySchema(argument, scope?.query));
        if (found !== undefined) broken(found);
      }
    }
  }
  const refused = refusalOf(problems);
  if (refused !== undefined) return refused;
  const explicit = Object.fromEntries(
    Object.entries(document).filter(([name]) => !filled.includes(name)),
  );
  const broken = constraintFailure(operation, explicit);
  if (broken !== undefined) return broken;
  const definition = operation.definition;
  let values: unknown = document;
  if (definition !== undefined) {
    const decoded = decodeInput(definition.spec.input, document);
    if ("issues" in decoded) {
      const issue = decoded.issues[0];
      const path = issue?.path ?? [];
      // the library's own text may quote the value it refused (an Effect Schema issue does), so the answer says only where
      return failureOf("INPUT_INVALID", {
        message: path.length === 0 ? "the input document is not valid" : "an argument is not valid",
        reason: "INVALID_VALUE",
        field: pointer(...path),
      });
    }
    values = decoded.value;
    for (const validator of definition.spec.validators ?? []) {
      const refusal = validator.check(values);
      if (refusal === undefined) continue;
      return failureOf(validator.error.code, {
        message: refusal.message,
        ...(refusal.reason === undefined ? {} : { reason: refusal.reason }),
        field: refusal.field ?? `/${validator.arguments[0] ?? ""}`,
      });
    }
  }
  // field selection (ATIP-0030 1.1): `fields` is read against the output the request selects (ATIP-0030 6), which only
  // the answer names (`selectionOf`), so before the run only a path that no output of the operation selects is refused
  const requested = document["fields"] as ReadonlyArray<string> | undefined;
  if (requested !== undefined) {
    const declaring = outputsOf(operation).filter((output) => isJsonObject(output["fields"]));
    const unknown = fieldsFailure(operation, declaring, requested);
    if (unknown !== undefined) return unknown;
  }
  return { values, echo: document };
};

// ---------------------------------------------------------------------------------------------------- running

/** The operations of a catalog that are a monitor, with the start operation's async declaration. */
const startOf = (catalog: Catalog, monitor: string): AnyOperation | undefined =>
  [...catalog.operations.values()].find(
    (operation) => operation.definition?.spec.async?.monitor === monitor,
  )?.definition;

/** The step that waits on accepted work (ATIP-0044 1.1): the monitor with the work's `id` and `wait`. */
const waitStep = (catalog: Catalog, monitor: string, id: string): Step => {
  const reason = startOf(catalog, monitor)?.spec.async?.reason ?? "wait for the work to end";
  return { operation: monitor, arguments: { id, wait: true }, reason };
};

/**
 * What the operation's code answered: its data, or a failure. `defect` marks a failure the code did not answer itself
 * (a throw, a die, an interruption), or may not answer (a code the operation does not declare, a returned `INTERNAL`):
 * what it had done by then is unknown.
 */
type Outcome<D> =
  | { readonly kind: "data"; readonly value: D }
  | { readonly kind: "failure"; readonly failure: ToolFailure; readonly defect: boolean };

/**
 * What an `INTERNAL` answer says of a defect: no thrown text, no stack and nothing of an undeclared failure, which may
 * hold a host name, a credential or a query. These go to `RequestContext.defect` only.
 */
const DEFECT_MESSAGE = "an unexpected defect";

/** The `RequestContext` of a request, looked up from the objects its code is called with, which never show it. */
const hosts = new WeakMap<object, HostContext>();

/** Reports a defect to the binding that asked for them; what the binding does with it never reaches the request. */
const reportDefect = (hook: ((error: unknown) => void) | undefined, error: unknown): void => {
  try {
    hook?.(error);
  } catch {
    // a report the binding could not take is dropped
  }
};

/** An undeclared failure is logged once: by the request's `defect` hook, or else as one line on `console.error`. */
const reportUndeclared = (
  hook: ((error: unknown) => void) | undefined,
  failure: UndeclaredFailure,
): void => {
  if (hook !== undefined)
    try {
      hook(failure);
      return;
    } catch {
      // the hook did not take it: the line does
    }
  console.error(failure.message);
};

/**
 * Whether the code of operation `id` may answer `code`: what its CLI catalog lists in `errors`, or what its features imply
 * (ATIP-0022 5.2). The CLI catalog on every binding: the others drop `input.batch`, and with it `BATCH_INCOMPLETE`.
 * `INTERNAL` is implied, but returned by the code it is judged as undeclared: its text is usually that of a caught error.
 */
const declared = (core: Core, id: string, code: string): boolean => {
  if (code === "INTERNAL") return false;
  const { document, arguments: args } = core.catalog.operations.get(id) as CatalogOperation;
  const listed = document["errors"] as ReadonlyArray<string> | undefined;
  return listed?.includes(code) === true || impliedCodes(document, args).includes(code);
};

/**
 * Runs a piece of the operation's code, called for the request `from`; a throw while it builds its effect is a defect like
 * one while the effect runs. A failure of a code the operation may not answer becomes the same `INTERNAL` as a throw.
 */
const run = async <D>(
  core: Core,
  from: ContextRequest,
  code: () => Effect.Effect<D, unknown>,
): Promise<Outcome<D>> => {
  const exit = await Effect.runPromiseExit(Effect.suspend(code));
  if (Exit.isSuccess(exit)) return { kind: "data", value: exit.value };
  const error = Cause.findErrorOption(exit.cause);
  const host = hosts.get(from);
  if (Option.isSome(error) && error.value instanceof ToolFailure) {
    const failure: ToolFailure = error.value;
    if (declared(core, from.operation, failure.code))
      return { kind: "failure", failure, defect: false };
    reportUndeclared(host?.defect, new UndeclaredFailure(from.operation, failure, host?.requestId));
  } else reportDefect(host?.defect, Cause.squash(exit.cause));
  return {
    kind: "failure",
    failure: failureOf("INTERNAL", { message: DEFECT_MESSAGE }),
    defect: true,
  };
};

/** The timeout of `authorize`. */
class AuthorizeTimeout extends Error {}

/** `authorize`'s answer, or its throw, or the timeout, whichever comes first; a later answer or throw is dropped. */
const answerWithin = (
  authorization: Authorization,
  request: AuthorizeRequest,
): Promise<unknown> => {
  const { promise, resolve, reject } = Promise.withResolvers<unknown>();
  const { timeout } = authorization;
  const timer =
    timeout === undefined
      ? undefined
      : setTimeout(
          () => reject(new AuthorizeTimeout(`authorize gave no answer within ${timeout} ms`)),
          timeout,
        );
  // a throw before the first await is a rejection like any other; a settled promise ignores what comes after the timeout
  new Promise<unknown>((done) => done(authorization.check(request)))
    .then(resolve, reject)
    .finally(() => clearTimeout(timer));
  return promise;
};

/** A deep copy of the arrays and plain objects of `value`, frozen: what `authorize` is given, so that writing to it changes nothing the handler sees. */
const frozenCopy = <T>(value: T): T => {
  if (Array.isArray(value)) return Object.freeze(value.map(frozenCopy)) as T;
  if (
    value !== null &&
    typeof value === "object" &&
    (Object.getPrototypeOf(value) === Object.prototype || Object.getPrototypeOf(value) === null)
  )
    return Object.freeze(
      Object.fromEntries(Object.entries(value).map(([key, member]) => [key, frozenCopy(member)])),
    ) as T;
  return value;
};

/**
 * The failure that stops a request before any code of its operation runs, or `undefined` when `authorize` let it proceed. Only
 * an answer of `undefined` proceeds: a failure of a code in the registry refuses with that code; a throw, a timeout, a
 * failure of a code in no registry and any other answer refuse with `INTERNAL`.
 */
const authorizeFailure = async (
  core: Core,
  request: AuthorizeRequest,
  hook: RequestContext["defect"],
): Promise<ToolFailure | undefined> => {
  let answer: unknown;
  try {
    answer = await answerWithin(core.authorization as Authorization, frozenCopy(request));
  } catch (error) {
    reportDefect(hook, error);
    return failureOf("INTERNAL", {
      message: error instanceof AuthorizeTimeout ? error.message : DEFECT_MESSAGE,
    });
  }
  if (answer === undefined) return undefined;
  if (!(answer instanceof ToolFailure))
    return failureOf("INTERNAL", { message: "authorize answered neither undefined nor a failure" });
  if (!core.registry.has(answer.code))
    return failureOf("INTERNAL", {
      message: `authorize answered ${answer.code}, which is in no registry`,
    });
  return answer;
};

/** Whether `authorize` is asked about this operation: every operation of the tool, the discovery builtins only when the tool asks for them. */
const authorizes = (core: Core, id: string): boolean =>
  core.authorization !== undefined &&
  (core.authorization.discovery ||
    (id !== "schema" && id !== "skills.list" && id !== "skills.get"));

/**
 * The request's context from the operation's resolver (ATIP-0001 1.6, ATIP-0024 1.1 step 4): `undefined` without one, the failure it
 * answered, or `INTERNAL` for a defect. It runs before a key is reserved, so nothing has happened when it fails.
 */
const resolveContext = async (
  core: Core,
  definition: AnyOperation,
  validated: Validated,
  request: Parameters<NonNullable<AnyOperation["spec"]["context"]>>[1],
): Promise<JsonObject | ToolFailure | undefined> => {
  const resolver = definition.spec.context;
  if (resolver === undefined) return undefined;
  const outcome = await run(core, request, () => resolver(validated.values, request));
  if (outcome.kind === "failure") return outcome.failure;
  if (!isJsonObject(outcome.value))
    return failureOf("INTERNAL", {
      message: `${definition.spec.operation}: its context resolver answered no object`,
    });
  return outcome.value;
};

/**
 * The arguments as the steps of ATIP-0024 1.1 step 4 see them (ATIP-0056 3.2): where the operation has a `resolve` and it
 * gave an identifier's digits their whole value, a copy with it. It runs before `authorize` and the context resolver, so
 * that neither decides on digits; `resolve` looks only among what the caller of `request` may see.
 */
const resolveArguments = async (
  core: Core,
  operation: CatalogOperation,
  validated: Validated,
  request: ContextRequest,
  host: HostContext,
): Promise<Validated | ToolFailure> => {
  const resolve = operation.definition?.spec.resolve;
  if (resolve === undefined) return validated;
  hosts.set(request, host);
  const outcome = await run(core, request, () => resolve(validated.values, request));
  if (outcome.kind === "failure") return outcome.failure;
  const values = validated.values as Record<string, unknown>;
  const changed: Record<string, Json> = {};
  for (const [name, value] of Object.entries(outcome.value)) {
    if (value === values[name]) continue;
    if (!isJson(value))
      return failureOf("INTERNAL", {
        message: `${request.operation}: its resolve answered ${name} with no JSON value`,
      });
    changed[name] = value;
  }
  if (Object.keys(changed).length === 0) return validated;
  return {
    ...validated,
    values: { ...values, ...changed },
    echo: { ...validated.echo, ...changed },
  };
};

/** Whether a request makes no effect: a dry run (ATIP-0042 1), or a destructive operation's preview (ATIP-0041 1.1). */
const changesNothing = (operation: CatalogOperation, validated: Validated): boolean => {
  const values = validated.values as Record<string, unknown>;
  return (
    values["dryRun"] === true ||
    (operation.definition?.spec.effect === "destructive" && values["commit"] !== true)
  );
};

/**
 * The idempotency key a request reserves (ATIP-0043 1): none for a request without one, of a tool without a store, or
 * for a request that changes nothing (step 7).
 */
const keyOf = (
  core: Core,
  operation: CatalogOperation,
  validated: Validated,
): string | undefined => {
  const key = validated.key ?? validated.echo["idempotencyKey"];
  return typeof key === "string" &&
    core.idempotency !== undefined &&
    !changesNothing(operation, validated)
    ? key
    : undefined;
};

/** `envelope` without the mark `successEnvelope` leaves for a batch report: what a single request is answered. */
const published = (envelope: Envelope): Envelope => {
  if (envelope["unchanged"] !== true) return envelope;
  const { unchanged: _mark, ...sent } = envelope;
  return sent;
};

/**
 * The projection of an answer that follows `output` (ATIP-0030 6): by that output's declaration and its default, so an
 * answer of an output that declares no `fields` is not cut. A requested path that only another output selects is known
 * only now. A request that made no effect is refused as for any unknown path. After an effect a refusal would be untrue,
 * and cutting by the paths left would drop what was asked for: the answer stays whole, without `meta.fields`.
 */
const selectionOf = (
  operation: CatalogOperation,
  validated: Validated,
  output: JsonObject | undefined,
): { readonly records: string; readonly plan: Selection } | ToolFailure | undefined => {
  if (output === undefined || !isJsonObject(output["fields"])) return undefined;
  const fields = output["fields"] as unknown as FieldsDeclaration;
  const requested = validated.echo["fields"] as ReadonlyArray<string> | undefined;
  const unknown =
    requested === undefined ? undefined : fieldsFailure(operation, [output], requested);
  if (
    unknown !== undefined &&
    (operation.document["effect"] === "read" || changesNothing(operation, validated))
  )
    return unknown;
  // two scopes (ATIP-0032 2): the top level by `fields` or the default, each included relation by its own selection
  const relations = relationsOf(operation, validated.echo["include"]);
  const plan =
    unknown === undefined
      ? selectionPlan(fields, requested, relations)
      : selectionPlan(undefined, undefined, relations);
  // a relation the request does not include is absent from every record (ATIP-0032 2 rule 1), projected or not
  return plan.meta === undefined && plan.excluded.length === 0
    ? undefined
    : { records: fields.records, plan };
};

/** The success envelope of a handler's value (ATIP-0001 1): projection, page step, work and monitor steps. */
const successEnvelope = (
  catalog: Catalog,
  operation: CatalogOperation,
  validated: Validated,
  result: unknown,
): Envelope | ToolFailure => {
  const id = operation.document["operation"] as string;
  const definition = operation.definition;
  const answer = result instanceof Answer ? result : new Answer(result, {});
  const extras: AnswerExtras = answer.extras;
  let data = answer.data as Json;
  const next: Array<Step> = [...(extras.next ?? [])];
  let work: Required<NonNullable<AnswerExtras["work"]>> | undefined;
  // a dry run or a preview accepts no work, even of an operation that does
  if (definition?.spec.async !== undefined && !changesNothing(operation, validated)) {
    if (extras.work === undefined)
      return failureOf("INTERNAL", { message: `${id} accepted work without answering its id` });
    work = { ...extras.work, state: "working" };
    next.unshift(waitStep(catalog, definition.spec.async.monitor, extras.work.id));
  } else if (extras.work !== undefined) {
    work = { ...extras.work, state: extras.work.state ?? "working" };
    if (work.state === "working" && validated.echo["wait"] !== true)
      next.unshift(waitStep(catalog, id, work.id));
  }
  const reports = outputsOf(operation).filter((output) => output["batch"] !== true);
  const outputName = extras.output;
  if (reports.length > 1 && outputName === undefined)
    return failureOf("INTERNAL", {
      message: `${id} declares several outputs and its answer names none`,
    });
  const output =
    outputName === undefined
      ? reports[0]
      : reports.find((candidate) => refName(candidate["schemaRef"] as string) === outputName);
  const selection = selectionOf(operation, validated, output);
  if (selection instanceof ToolFailure) return selection;
  if (selection !== undefined) data = project(data, selection.records, selection.plan);
  if (extras.page?.nextCursor !== undefined)
    next.push({
      operation: id,
      arguments: { ...validated.echo, cursor: extras.page.nextCursor },
      reason: "the next page",
    });
  return {
    ok: true,
    data,
    ...(extras.unchanged === true ? { unchanged: true } : {}),
    meta: {
      ...baseMeta(
        catalog,
        id,
        typeof output?.["schemaVersion"] === "string"
          ? output["schemaVersion"]
          : schemaVersionOf(operation),
      ),
      ...(reports.length > 1 && outputName !== undefined ? { output: outputName } : {}),
      ...(work === undefined ? {} : { work: work as unknown as Json }),
      ...(extras.warnings === undefined || extras.warnings.length === 0
        ? {}
        : { warnings: extras.warnings as unknown as Json }),
      ...(extras.coverage === undefined ? {} : { coverage: extras.coverage }),
      ...(selection?.plan.meta === undefined ? {} : { fields: [...selection.plan.meta] }),
      ...(extras.page === undefined ? {} : { page: extras.page as unknown as Json }),
      ...(extras.truncated === undefined ? {} : { truncated: extras.truncated as unknown as Json }),
      ...(next.length === 0 ? {} : { next: next as unknown as Json }),
    },
  };
};

const withoutCommit = (echo: JsonObject): JsonObject =>
  Object.fromEntries(
    Object.entries(echo).filter(([name]) => name !== "commit" && name !== "planDigest"),
  );

/** A failure envelope of an operation that resolved, with the steps the core adds (a monitor's wait again). */
const operationFailure = (
  core: Core,
  operation: CatalogOperation,
  validated: Validated | undefined,
  failure: ToolFailure,
): Envelope => {
  const id = operation.document["operation"] as string;
  const next: Array<Step> = [];
  if (
    validated !== undefined &&
    conditionOf(failure.code) === "TIMEOUT" &&
    failure.details.work !== undefined
  )
    next.push({ operation: id, arguments: validated.echo, reason: "wait again" });
  return failureEnvelope(core, id, schemaVersionOf(operation), failure, { next });
};

/** The envelope of what the operation's code answered. */
const answerOf = (
  core: Core,
  catalog: Catalog,
  operation: CatalogOperation,
  validated: Validated,
  outcome: Outcome<unknown>,
): Envelope => {
  if (outcome.kind === "failure")
    return operationFailure(core, operation, validated, outcome.failure);
  const envelope = successEnvelope(catalog, operation, validated, outcome.value);
  return envelope instanceof ToolFailure
    ? operationFailure(core, operation, validated, envelope)
    : envelope;
};

/**
 * How a run leaves its idempotency key (ATIP-0043 1): `settle` (an answer: a success, or a failure that ran), `release`
 * (nothing happened: a refusal, ATIP-0008 2, or a defect before the code that makes the effect was entered) or `unknown`
 * (the code that makes the effect, the handler or a destructive operation's `commit`, broke after it was entered, or
 * failed with a code the operation does not declare, so the work may have started: step 5).
 */
type Finish = "settle" | "release" | "unknown";

/** The answer of a run and how it leaves its key. */
interface Ran {
  readonly envelope: Envelope;
  readonly finish: Finish;
}

const refusal = (envelope: Envelope): boolean => {
  const error = envelope["error"];
  return isJsonObject(error) && error["refused"] === true;
};

/** The note of the plan shown to the party of a request: where it is kept and under which key. */
interface Note {
  readonly store: PlanStore;
  readonly key: string;
}

/**
 * The note of a request (ATIP-0041 1.6): none for an operation that remembers no plan, and none without a party the
 * embedder names. It is scoped to the tool, the operation, the context, the caller, the party and what determines the plan.
 */
const noteOf = (
  core: Core,
  catalog: Catalog,
  id: string,
  validated: Validated,
  context: OperationContext<unknown>,
): Note | undefined => {
  const declaration = core.catalog.operations.get(id) as CatalogOperation;
  if (declaration.document["planMemory"] === undefined) return undefined;
  const host = hosts.get(context);
  const store = host?.plans ?? core.plans;
  if (store === undefined || host?.session === undefined || host.session === "") return undefined;
  const scope = JSON.stringify([
    catalog.tool,
    id,
    context.context === undefined ? null : sortedJson(context.context),
    context.caller ?? null,
    host.session,
    planPayload(declaration, validated),
  ]);
  return { store, key: sha256Hex(new TextEncoder().encode(scope)) };
};

/**
 * The answer of a successful preview once its plan is the party's note: its commit step leaves `planDigest` out, and
 * where the party is not shown it (`hidden`) so does its data. A request with `cursor` changes no note, so it does that
 * only when the note holds this plan already. A store that cannot leaves the answer whole.
 */
const remembered = async (
  note: Note,
  digest: string,
  cursor: unknown,
  envelope: Envelope,
  context: OperationContext<unknown>,
  hidden: boolean,
): Promise<Envelope> => {
  try {
    if (cursor === undefined) await note.store.write(note.key, digest);
    else if ((await note.store.read(note.key)) !== digest) return envelope;
  } catch (error) {
    reportDefect(hosts.get(context)?.defect, error);
    return envelope;
  }
  const meta = envelope["meta"] as JsonObject;
  // a preview's first step is its commit step (ATIP-0041 1.1)
  const [step, ...rest] = meta["next"] as [JsonObject, ...Array<JsonObject>];
  const carried = step["arguments"] as JsonObject;
  const { planDigest: _digest, ...args } = carried;
  return {
    ...envelope,
    ...(hidden ? { data: omitKeys(envelope["data"] as JsonObject, ["planDigest"]) } : {}),
    meta: { ...meta, next: [{ ...step, arguments: args }, ...rest] },
  };
};

/** What an `INTERNAL` answer says when the store of notes failed before this request ran anything. */
const NOTE_NOT_READ = "the shown plan could not be looked up; this request started nothing";

/** Runs a validated request: preview and commit, the handler (ATIP-0024 1.1 step 4). */
const execute = async (
  core: Core,
  catalog: Catalog,
  operation: CatalogOperation,
  validated: Validated,
  context: OperationContext<unknown>,
): Promise<Ran> => {
  const definition = operation.definition as AnyOperation;
  const id = definition.spec.operation as string;
  const values = validated.values as Record<string, unknown>;
  /** The answer of `outcome`, and how it leaves the key; `defect` is how a defect of this code leaves it. */
  const ran = (outcome: Outcome<unknown>, defect: Finish): Ran => {
    const envelope = answerOf(core, catalog, operation, validated, outcome);
    if (outcome.kind === "failure" && outcome.defect) return { envelope, finish: defect };
    return { envelope, finish: refusal(envelope) ? "release" : "settle" };
  };
  if (definition.spec.effect !== "destructive")
    return ran(
      await run(core, context, () =>
        (definition.handler as Handler<unknown, unknown, unknown, unknown>)(values, context),
      ),
      "unknown",
    );
  const halves = definition.handler as DestructiveHandler<unknown, unknown, unknown>;
  const preview = withoutCommit(validated.echo);
  // the first page of a new plan: the cursor of the plan that is gone resumes nothing (ATIP-0041 1.3)
  const first = Object.fromEntries(Object.entries(preview).filter(([name]) => name !== "cursor"));
  const commit = values["commit"] === true;
  const given = values["planDigest"] as string | undefined;
  // the party is not shown a digest, unless it sent one all the same (ATIP-0041 1.7)
  const hidden =
    hosts.get(context)?.planDigestHidden === true && operation.document["planMemory"] !== undefined;
  const unnamed = hidden && given === undefined;
  /** A refusal of the commit that leads to a new preview. */
  const again = (
    code: "PLAN_STALE" | "INPUT_INVALID",
    message: string,
    field = unnamed ? "/commit" : "/planDigest",
  ): Ran => {
    const text = unnamed ? "preview again" : "preview again for a new digest";
    const failure = failureOf(code, {
      message,
      ...(code === "INPUT_INVALID" ? { reason: "CONSTRAINT" } : {}),
      field,
      hint: { text, operation: id, arguments: first },
    });
    return {
      envelope: failureEnvelope(core, id, schemaVersionOf(operation), failure, {
        next: [{ operation: id, arguments: first, reason: text }],
      }),
      finish: "release",
    };
  };
  const nothingShown = (): Ran =>
    again(
      "INPUT_INVALID",
      unnamed
        ? "commit needs a preview that was shown to you"
        : "commit without planDigest needs a preview that was shown to you",
    );
  const note = noteOf(core, catalog, id, validated, context);
  let shown = given;
  // only an operation that remembers plans passes its constraints with a commit and no digest
  if (commit && given === undefined) {
    try {
      shown = await note?.store.read(note.key);
    } catch (error) {
      return {
        envelope: storeFailure(core, operation, context, error, NOTE_NOT_READ),
        finish: "release",
      };
    }
    if (shown === undefined) return nothingShown();
  }
  // the plan makes no effect (ATIP-0008 2): a defect in it changed nothing
  const planned = await run(core, context, () => halves.plan(values, context));
  if (planned.kind === "failure") return ran(planned, "release");
  const plan = planned.value as Plan<Record<string, Json>>;
  // the key determines no effect, so a preview without it covers the commit that carries it (ATIP-0041 1.2)
  const { idempotencyKey: _key, ...inputs } = preview;
  const digest =
    plan.digest ??
    planDigest({ operation: id, arguments: inputs, effects: plan.effects, data: plan.data });
  if (!commit) {
    const previewed = ran(
      {
        kind: "data",
        value: new Answer(
          { ...plan.data, committed: false, planDigest: digest, effects: plan.effects },
          {
            next: [
              {
                operation: id,
                arguments: { ...preview, commit: true, planDigest: digest },
                reason: "carry out exactly this plan",
              },
            ],
          },
        ),
      },
      "release",
    );
    if (note === undefined || previewed.envelope["ok"] !== true) return previewed;
    return {
      ...previewed,
      envelope: await remembered(
        note,
        digest,
        values["cursor"],
        previewed.envelope,
        context,
        hidden,
      ),
    };
  }
  if (shown !== digest)
    return again(
      "PLAN_STALE",
      plan.staleMessage ?? "the plan changed since the preview; nothing was changed",
      // a digest from the note has no argument to name (ATIP-0041 1.6)
      given === undefined ? "/commit" : "/planDigest",
    );
  if (note !== undefined) {
    // the note is taken as the work begins, in one step, so that two commits cannot use one preview
    let taken: string | undefined;
    try {
      taken = await note.store.take(note.key);
    } catch (error) {
      return {
        envelope: storeFailure(core, operation, context, error, NOTE_NOT_READ),
        finish: "release",
      };
    }
    if (given === undefined && taken !== digest) return nothingShown();
  }
  const committed = await run(core, context, () => halves.commit(values, plan, context));
  if (committed.kind === "failure") return ran(committed, "unknown");
  return ran({ kind: "data", value: committedReport(plan.data, committed.value) }, "unknown");
};

/** A destructive operation's report after its commit: the plan's data, `committed: true`, and what the commit answered. */
const committedReport = (planned: unknown, value: unknown): Answer<unknown> => {
  const result = value instanceof Answer ? value : new Answer(value, {});
  return new Answer(
    { ...(planned as JsonObject), committed: true, ...(result.data as JsonObject) },
    result.extras,
  );
};

/** What an `INTERNAL` answer says when the store failed before this request ran anything. */
const KEY_NOT_READ = "the idempotency key could not be looked up; this request started nothing";
/** What it says when the store failed after the work ended. */
const KEY_NOT_WRITTEN =
  "the outcome could not be recorded under the idempotency key; whether the work was applied is unknown";

/** The answer when the store threw `error`, which may quote a query and goes to the `defect` hook alone. */
const storeFailure = (
  core: Core,
  operation: CatalogOperation,
  context: OperationContext<unknown>,
  error: unknown,
  message: string,
): Envelope => {
  reportDefect(hosts.get(context)?.defect, error);
  const id = operation.document["operation"] as string;
  const failure = failureOf("INTERNAL", { message });
  return failureEnvelope(core, id, schemaVersionOf(operation), failure);
};

/** Marks the key of `scope` unknown. A store that cannot changes no answer: one that says so is true either way. */
const markUnknown = async (
  core: Core,
  context: OperationContext<unknown>,
  scope: string,
): Promise<void> => {
  try {
    await core.idempotency?.markUnknown(scope);
  } catch (error) {
    reportDefect(hosts.get(context)?.defect, error);
  }
};

/**
 * Finishes the key of `scope` and gives the answer of the request. When the store cannot settle it, the answer is
 * `INTERNAL`: a store may keep the row in the transaction of the work, so nobody knows whether that was applied. A
 * refusal stays true and is given. The key is then marked unknown, so that no request waits on it forever.
 */
const finishKey = async (
  core: Core,
  operation: CatalogOperation,
  context: OperationContext<unknown>,
  scope: string,
  finish: Finish,
  envelope: Envelope,
): Promise<Envelope> => {
  try {
    if (finish === "settle") await core.idempotency?.settle(scope, envelope);
    else if (finish === "release") await core.idempotency?.release(scope);
    else await markUnknown(core, context, scope);
    return envelope;
  } catch (error) {
    const failure = storeFailure(core, operation, context, error, KEY_NOT_WRITTEN);
    await markUnknown(core, context, scope);
    return finish === "settle" ? failure : envelope;
  }
};

/**
 * Runs a request whose key it holds `in-flight`, then finishes the key, whatever happens, so that no request waiting
 * on it waits forever. A refusal frees the key: nothing happened. An unknown outcome keeps the key reserved and bound
 * to its payload (ATIP-0043 1 steps 4 and 5): a repeat with another payload is refused, and one with the same payload
 * reconciles, or runs again once when the operation is `replay-safe` without a reconciliation. `nothingDone` is how a run
 * that did nothing leaves the key: `release`, or `unknown` for that second run, which says nothing of the first one
 * (step 8).
 */
const executeHeld = async (
  core: Core,
  catalog: Catalog,
  operation: CatalogOperation,
  validated: Validated,
  context: OperationContext<unknown>,
  scope: string,
  nothingDone: "release" | "unknown" = "release",
): Promise<Envelope> => {
  let ran: Ran;
  try {
    ran = await execute(core, catalog, operation, validated, context);
  } catch (defect) {
    reportDefect(hosts.get(context)?.defect, defect);
    const id = operation.document["operation"] as string;
    ran = {
      envelope: failureEnvelope(
        core,
        id,
        schemaVersionOf(operation),
        failureOf("INTERNAL", { message: DEFECT_MESSAGE }),
      ),
      finish: "unknown",
    };
  }
  const finish = ran.finish === "release" ? nothingDone : ran.finish;
  return finishKey(core, operation, context, scope, finish, ran.envelope);
};

/**
 * An answer with idempotency (ATIP-0043 1): a repeat returns the first answer, another payload under the key is refused,
 * and a repeat of a key whose first outcome is unknown reconciles or is refused. A request that changes nothing uses no
 * key (step 7).
 */
const executeOnce = async (
  core: Core,
  catalog: Catalog,
  operation: CatalogOperation,
  validated: Validated,
  context: OperationContext<unknown>,
): Promise<Envelope> => {
  const key = keyOf(core, operation, validated);
  if (key === undefined)
    return (await execute(core, catalog, operation, validated, context)).envelope;
  // a request with a key has a store to keep it
  const store = core.idempotency as IdempotencyStore;
  const id = operation.document["operation"] as string;
  // the context joins the scope in its canonical form: one key in two contexts is two keys (ATIP-0043 1 step 1)
  const scope = JSON.stringify([
    catalog.tool,
    id,
    context.caller ?? null,
    context.context === undefined ? null : sortedJson(context.context),
    key,
  ]);
  const declaration = core.catalog.operations.get(id) as CatalogOperation;
  const fingerprint = fingerprintOf(declaration, validated);
  let hold: Awaited<ReturnType<IdempotencyStore["reserve"]>>;
  try {
    hold = await store.reserve(scope, fingerprint);
  } catch (error) {
    return storeFailure(core, operation, context, error, KEY_NOT_READ);
  }
  if (hold.kind === "reserved")
    return executeHeld(core, catalog, operation, validated, context, scope);
  if (!samePayload(declaration, hold.fingerprint, fingerprint))
    return failureEnvelope(
      core,
      id,
      schemaVersionOf(operation),
      failureOf("IDEMPOTENCY_KEY_CONFLICT", {
        message: "the key was used with other arguments",
        field: "/idempotencyKey",
        hint: { text: "use a new key" },
      }),
    );
  let held: HeldOutcome;
  let claimed: boolean;
  try {
    held = await hold.outcome;
    claimed = held.state === "unknown" && (await store.claim(scope));
  } catch (error) {
    return storeFailure(core, operation, context, error, KEY_NOT_READ);
  }
  if (held.state === "settled") return held.answer;
  // the key's request refused, so nothing happened: this request reserves the key anew and runs. An unknown key is
  // taken by the one repeat that claims it, and the others wait on that one as on any key in flight: it reconciles, or,
  // for a `replay-safe` operation without a reconciliation (`defineOperation` allows no other keyed operation without
  // one), runs the work again (ATIP-0043 1 step 5), and the key stays unknown if that run does nothing (step 8)
  if (!claimed) return executeOnce(core, catalog, operation, validated, context);
  if (operation.definition?.spec.reconciliation === undefined)
    return executeHeld(core, catalog, operation, validated, context, scope, "unknown");
  return reconcile(core, catalog, operation, validated, context, scope);
};

/**
 * A repeat that claimed a key whose first outcome is unknown (ATIP-0043 1 step 5): the operation's reconciler asks the
 * system that holds the effect. Work found done settles the key with its answer; work that never started runs now,
 * under the claim; otherwise the key goes back to unknown and the repeat is refused with the operation's `REQUIRED`
 * code, naming the inspection step.
 */
const reconcile = async (
  core: Core,
  catalog: Catalog,
  operation: CatalogOperation,
  validated: Validated,
  context: OperationContext<unknown>,
  scope: string,
): Promise<Envelope> => {
  const definition = operation.definition as AnyOperation;
  const reconciliation = definition.spec.reconciliation as Reconciliation<
    unknown,
    unknown,
    unknown
  >;
  const values = validated.values as Record<string, unknown>;
  const reconciler = reconciliation.reconcile;
  const found =
    reconciler === undefined
      ? undefined
      : await run(core, context, () => reconciler(values, context));
  if (found?.kind === "data" && found.value.outcome === "done") {
    const data =
      definition.spec.effect === "destructive"
        ? committedReport({}, found.value.data)
        : found.value.data;
    const envelope = answerOf(core, catalog, operation, validated, { kind: "data", value: data });
    return finishKey(core, operation, context, scope, "settle", envelope);
  }
  if (found?.kind === "data" && found.value.outcome === "not-started")
    return executeHeld(core, catalog, operation, validated, context, scope);
  if (found?.kind === "failure" && !found.defect) {
    // a failure that ran is how the work ended; a refusal (the system that holds the effect is unavailable) answers
    // this repeat only
    const envelope = answerOf(core, catalog, operation, validated, found);
    const finish = refusal(envelope) ? "unknown" : "settle";
    return finishKey(core, operation, context, scope, finish, envelope);
  }
  await markUnknown(core, context, scope);
  const id = definition.spec.operation as string;
  const step = reconciliation.inspect(values);
  const text = step.reason ?? "see whether the work of the first request with this key happened";
  const required = failureOf(reconciliation.error.code, {
    message:
      "the outcome of the first request with this key is unknown, so the key stays reserved; nothing was started again",
    field: "/idempotencyKey",
    hint: { text, operation: step.operation, arguments: step.arguments },
  });
  return failureEnvelope(core, id, schemaVersionOf(operation), required, {
    next: [{ ...step, reason: text }],
  });
};

// ---------------------------------------------------------------------------------------------------- builtins

const schemaFailure = (core: Core, failure: ToolFailure): Answer_ =>
  single(failureEnvelope(core, "schema", core.catalog.contractVersion, failure));

const refusedSelector = (field: string): ToolFailure =>
  failureOf("INPUT_INVALID", {
    message: "the schema operation refuses this selector",
    reason: "INVALID_VALUE",
    field,
  });

/** The `schema` operation (ATIP-0022 1) over a binding's catalog. */
const schemaAnswer = (core: Core, catalog: Catalog, args: JsonObject): Answer_ => {
  const answer = (data: JsonObject, meta?: JsonObject): Answer_ => ({
    kind: "envelope",
    envelope: {
      ok: true,
      data,
      meta: { ...baseMeta(catalog, "schema", catalog.contractVersion), ...meta },
    },
  });
  if (args["errors"] === true)
    return answer({ kind: "errors", errors: catalog.errors as unknown as Json });
  if (args["warnings"] === true)
    return answer({ kind: "warnings", warnings: catalog.warnings as unknown as Json });
  if (typeof args["error"] === "string") {
    const entry = catalog.errors.find((row) => row.code === args["error"]);
    return entry === undefined
      ? schemaFailure(core, refusedSelector("/error"))
      : answer({ kind: "error", error: entry as unknown as Json });
  }
  if (typeof args["warning"] === "string") {
    const entry = catalog.warnings.find((row) => row.code === args["warning"]);
    return entry === undefined
      ? schemaFailure(core, refusedSelector("/warning"))
      : answer({ kind: "warning", warning: entry as unknown as Json });
  }
  const selector =
    typeof args["collection"] === "string"
      ? "collection"
      : typeof args["operation"] === "string"
        ? "operation"
        : undefined;
  if (selector !== undefined) {
    const id = args[selector] as string;
    const operation = selector === "operation" ? catalog.operations.get(id) : undefined;
    const collection = catalog.collections.get(id);
    if (args["schemas"] === true) {
      if (operation !== undefined) return answer(operation.schemas);
      if (collection !== undefined) return schemaFailure(core, refusedSelector("/schemas"));
    } else if (operation !== undefined) return answer(operation.document);
    else if (collection !== undefined) return answer(collection);
    const prefix = splitId(id).collection;
    const known =
      selector === "operation" && prefix !== undefined && catalog.collections.has(prefix);
    const expected =
      selector === "collection"
        ? [...catalog.collections.keys()]
        : expectedAt(catalog, known ? id : undefined);
    return schemaFailure(
      core,
      failureOf("OPERATION_NOT_FOUND", {
        message:
          selector === "collection"
            ? "no collection has this id"
            : known
              ? "no operation of the collection has this id"
              : "no operation or collection has this id",
        field: `/${selector}`,
        expected,
        suggestions: suggest(id, expected),
      }),
    );
  }
  if (typeof args["search"] === "string")
    return answer({
      ...catalog.tree,
      query: args["search"],
      operations: search(catalog, args["search"]) as unknown as Json,
    });
  const [first] = catalog.collections.keys();
  if (catalog.binding !== "mcp" || first === undefined) return answer(catalog.tree);
  // ATIP-0022 3.1: `tools/list` names every operation already, so the entries of collections' operations are left out,
  // and the step lists those of the first collection
  return answer(
    {
      ...catalog.tree,
      operations: (catalog.tree["operations"] as ReadonlyArray<JsonObject>).filter(
        (entry) => splitId(entry["operation"] as string).collection === undefined,
      ),
    },
    {
      next: [
        {
          operation: "schema",
          arguments: { collection: first },
          reason: "a collection's operations are listed by its name",
        },
      ],
    },
  );
};

/** `error` without `planDigest` among the argument names it lists, its `details` too. */
const unlistedNames = (error: JsonObject): JsonObject => {
  const lists = ["expected", "suggestions", "details"].flatMap((member) => {
    const list = error[member];
    if (!Array.isArray(list)) return [];
    const kept =
      member === "details"
        ? list.map((detail: Json) => unlistedNames(detail as JsonObject))
        : list.filter((name: Json) => name !== "planDigest");
    return [[member, kept] as const];
  });
  return lists.length === 0 ? error : { ...error, ...Object.fromEntries(lists) };
};

/** `refused` as a party that is shown no `planDigest` reads it (ATIP-0041 1.7). */
const unlisted = (refused: Envelope): Envelope => ({
  ...refused,
  error: unlistedNames(refused["error"] as JsonObject),
});

/** The cursor of `skills.list` at `offset`: base64url of `skill:<offset>`, without padding. */
const skillCursor = (offset: number): string =>
  Buffer.from(`skill:${offset}`).toString("base64url");

/** The guide list `skills.list` (ATIP-0046 1.1), a page at a time. */
const skillsListAnswer = (
  core: Core,
  catalog: Catalog,
  operation: CatalogOperation,
  validated: Validated,
): Envelope => {
  const args = validated.echo;
  const guides = catalog.guides;
  let offset = 0;
  if (typeof args["cursor"] === "string") {
    const decoded = /^skill:(0|[1-9][0-9]*)$/.exec(
      Buffer.from(args["cursor"], "base64url").toString(),
    );
    offset = decoded === null ? -1 : Number(decoded[1]);
    if (offset < 0 || offset > guides.length) {
      return operationFailure(
        core,
        operation,
        validated,
        failureOf("CURSOR_INVALID", {
          message: "skills.list printed no such cursor",
          reason: "FOREIGN",
          field: "/cursor",
          hint: { text: "start again from the first page: repeat the request without cursor" },
        }),
      );
    }
  }
  const limit =
    args["all"] === true
      ? guides.length
      : (((validated.values as JsonObject)["limit"] as number | undefined) ?? guides.length);
  const page = guides.slice(offset, offset + limit);
  const end = offset + page.length;
  const paged = args["limit"] !== undefined || args["cursor"] !== undefined;
  const result = new Answer(
    { items: page.map((guide) => ({ id: guide.id, description: guide.description })) },
    {
      page: {
        returned: page.length,
        ...(end < guides.length ? { nextCursor: skillCursor(end) } : {}),
        ...(paged ? { total: guides.length } : {}),
      },
    },
  );
  return answerOf(core, catalog, operation, validated, { kind: "data", value: result });
};

/** The guide `skills.get` (ATIP-0046 1.1): the guide's text, or its full material with `full`. */
const skillsGetAnswer = (
  core: Core,
  catalog: Catalog,
  operation: CatalogOperation,
  validated: Validated,
): Envelope => {
  const args = validated.echo;
  const ids = catalog.guides.map((guide) => guide.id);
  const guide = catalog.guides.find((candidate) => candidate.id === args["id"]);
  if (guide === undefined)
    return operationFailure(
      core,
      operation,
      validated,
      failureOf("SKILL_NOT_FOUND", {
        message: "no guide has this id",
        field: "/id",
        expected: ids,
        suggestions: suggest(String(args["id"]), ids),
      }),
    );
  const full = args["full"] === true;
  const data = {
    id: guide.id,
    description: guide.description,
    text: full && guide.full !== undefined ? guide.full : guide.text,
    ...(full ? { full: guide.full !== undefined } : {}),
  };
  return answerOf(core, catalog, operation, validated, { kind: "data", value: data });
};

// ---------------------------------------------------------------------------------------------------- handle

/** A queue of stream lines a handler emits while it runs. */
const channel = () => {
  const buffer: Array<JsonObject> = [];
  let wake: (() => void) | undefined;
  let closed = false;
  return {
    push(line: JsonObject) {
      buffer.push(line);
      wake?.();
    },
    close() {
      closed = true;
      wake?.();
    },
    async *drain(): AsyncIterable<JsonObject> {
      for (;;) {
        while (buffer.length > 0) yield buffer.shift() as JsonObject;
        if (closed) return;
        await new Promise<void>((resolve) => {
          wake = resolve;
        });
        wake = undefined;
      }
    },
  };
};

/** The failure of an input of `bytes` bytes over the operation's `input.maxBytes` (ATIP-0019 6.1); `undefined` within it. */
export const tooLarge = (
  core: Core,
  operation: CatalogOperation,
  bytes: number,
): Envelope | undefined => {
  const max = (operation.document["input"] as JsonObject)["maxBytes"] as number;
  if (bytes <= max) return undefined;
  return failureEnvelope(
    core,
    operation.document["operation"] as string,
    schemaVersionOf(operation),
    failureOf("INPUT_TOO_LARGE", {
      message: `the input is ${bytes} bytes, over input.maxBytes ${max}`,
      reason: "TOO_MANY_BYTES",
      field: "",
    }),
  );
};

/**
 * A request with the key its MCP server gives it (ATIP-0043 1 step 9): a fresh one, or one of the operation, the payload
 * and an identity of the call the embedder knows, so that the same call delivered twice runs once and another operation
 * or payload is another key.
 */
const withServerKey = (
  core: Core,
  catalog: Catalog,
  id: string,
  validated: Validated,
  callIdentity: string | undefined,
): Validated => {
  if (catalog.binding !== "mcp" || !catalog.mcpFillsKeys) return validated;
  const declaration = core.catalog.operations.get(id) as CatalogOperation;
  if (!declaration.arguments.some((argument) => argument.name === "idempotencyKey"))
    return validated;
  const key = `mcp:${
    callIdentity === undefined
      ? crypto.randomUUID()
      : sha256Hex(
          new TextEncoder().encode(
            JSON.stringify([callIdentity, id, fingerprintOf(declaration, validated)]),
          ),
        )
  }`;
  return { ...validated, key, values: { ...(validated.values as object), idempotencyKey: key } };
};

/** One request on a binding's catalog (ATIP-0024 1.1), to one envelope or a stream. */
export const handle = async (
  core: Core,
  catalog: Catalog,
  request: Request,
  context: HostContext = {},
): Promise<Answer_> => {
  const operation = catalog.operations.get(request.operation);
  if (operation === undefined) return single(unresolved(core, catalog, request.operation));
  const id = request.operation;
  const document = request.arguments ?? {};
  const large = tooLarge(
    core,
    operation,
    context.bytes ?? new TextEncoder().encode(JSON.stringify(document)).length,
  );
  if (large !== undefined) return single(large);
  const checked = validate(catalog, operation, document, context.filled);
  if (checked instanceof ToolFailure) {
    const refused = failureEnvelope(core, id, schemaVersionOf(operation), checked);
    return single(
      context.planDigestHidden === true && operation.document["planMemory"] !== undefined
        ? unlisted(refused)
        : refused,
    );
  }
  const asking = {
    operation: id,
    binding: catalog.binding,
    ...(context.caller === undefined ? {} : { caller: context.caller }),
    request: checked.echo,
  };
  // the whole identifiers, before anything decides on them, reserves a key, computes a plan or reads a cursor
  const validated = await resolveArguments(core, operation, checked, asking, context);
  if (validated instanceof ToolFailure)
    return single(operationFailure(core, operation, checked, validated));
  const request_ = validated === checked ? asking : { ...asking, request: validated.echo };
  hosts.set(request_, context);
  // after the input passed validation and before any code of the operation runs: the context resolver, the handler, and
  // the answers of the discovery builtins when the tool asks for them
  if (authorizes(core, id)) {
    const refused = await authorizeFailure(
      core,
      { ...request_, arguments: validated.values as Readonly<Record<string, unknown>> },
      context.defect,
    );
    if (refused !== undefined) return single(operationFailure(core, operation, validated, refused));
  }
  if (id === "schema")
    return schemaAnswer(
      core,
      context.planDigestHidden === true ? withoutPlanDigest(catalog) : catalog,
      validated.echo,
    );
  if (id === "skills.list") return single(skillsListAnswer(core, catalog, operation, validated));
  if (id === "skills.get") return single(skillsGetAnswer(core, catalog, operation, validated));
  if (validated.echo["cursor"] === "") {
    // an empty cursor was printed by no operation (ATIP-0019 4.1, ATIP-0028 1.2): the first page is the way on
    return single(
      failureEnvelope(
        core,
        id,
        schemaVersionOf(operation),
        failureOf("CURSOR_INVALID", {
          message: "an empty cursor was printed by no operation",
          reason: "FOREIGN",
          field: "/cursor",
          hint: { text: "start again from the first page: repeat the request without cursor" },
        }),
      ),
    );
  }
  const streamOutput = outputsOf(operation).find((output) => output["kind"] === "stream");
  const lines = channel();
  const startLine: JsonObject = {
    type: "start",
    contract: CONTRACT,
    contractVersion: catalog.contractVersion,
    tool: catalog.tool,
    toolVersion: catalog.toolVersion,
    operation: id,
    schemaVersion: schemaVersionOf(operation),
  };
  const definition = operation.definition as AnyOperation;
  // the context, before a key is reserved (ATIP-0024 1.1 step 4); every answer from here on carries it (5.7)
  const resolved = await resolveContext(core, definition, validated, request_);
  if (resolved instanceof ToolFailure)
    return single(operationFailure(core, operation, validated, resolved));
  let started = false;
  const firstEvent = Promise.withResolvers<"event">();
  const handlerContext: OperationContext<unknown> = {
    ...request_,
    ...(resolved === undefined ? {} : { context: resolved }),
    // a report, not a control channel: whatever the binding does with it never reaches the handler
    progress: (message) => {
      try {
        context.progress?.(message);
      } catch {
        // a report the binding could not deliver is dropped, as the CLI and HTTP drop every one
      }
    },
    emit: async (event, options) => {
      if (streamOutput === undefined)
        throw new Error(`${id} has no stream output to emit an event on`);
      if (options?.id !== undefined && !isValidStreamEventId(options.id)) {
        throw new Error(
          `stream event id must be a non-empty single-line string without CR, LF, or NUL`,
        );
      }
      if (!started) {
        started = true;
        lines.push(startLine);
        firstEvent.resolve("event");
      }
      lines.push(
        options?.id !== undefined
          ? { type: "event", id: options.id, data: event as Json }
          : { type: "event", data: event as Json },
      );
    },
  };
  hosts.set(handlerContext, context);
  const keyed = withServerKey(core, catalog, id, validated, context.callIdentity);
  const running = executeOnce(core, catalog, operation, keyed, handlerContext).then((envelope) =>
    withContext(published(envelope), resolved),
  );
  if (streamOutput === undefined) return single(await running);
  // a stream starts at its first event, or at the end of a run that did not refuse (ATIP-0045 1.3)
  const first = await Promise.race([running.then(() => "done" as const), firstEvent.promise]);
  if (first === "done" && !started) {
    const envelope = await running;
    const error = envelope["error"];
    if (isJsonObject(error) && error["refused"] === true) return single(envelope);
    started = true;
    lines.push(startLine);
  }
  void running.then((envelope) => {
    lines.push({ type: "end", result: envelope });
    lines.close();
  });
  return { kind: "stream", lines: lines.drain() };
};

/** A failure's pointer and message moved under batch item `index` (ATIP-0047 2.2). */
const underItem = (failure: ToolFailure, index: number): ToolFailure => {
  const { details } = failure;
  const prefixed = (field: string | undefined) => `/${index}${field ?? ""}`;
  return failureOf(failure.code, {
    ...details,
    message: `item ${index}: ${details.message}`,
    field: prefixed(details.field),
    ...(details.details === undefined
      ? {}
      : {
          details: details.details.map((detail) => ({ ...detail, field: prefixed(detail.field) })),
        }),
  });
};

/**
 * One item of a batch as its report holds it, without the `index`. An item that reserves a key is the single request
 * with that key (ATIP-0047 2.5): it runs, replays, conflicts or reconciles in `executeOnce`, and the report keeps the
 * `data` or the `error` of that request's envelope. What else the envelope holds (accepted work, warnings, a page, next
 * steps, a failure's `data`) has no place in a report, as for an item without a key, whose handler's value is reported
 * as it answered it.
 */
const runItem = async (
  core: Core,
  catalog: Catalog,
  operation: CatalogOperation,
  validated: Validated,
  context: OperationContext<unknown>,
): Promise<JsonObject> => {
  if (keyOf(core, operation, validated) !== undefined) {
    const envelope = await executeOnce(core, catalog, operation, validated, context);
    return envelope["ok"] === true
      ? {
          status: envelope["unchanged"] === true ? "unchanged" : "written",
          data: envelope["data"] as Json,
        }
      : { status: "failed", error: envelope["error"] as Json };
  }
  const definition = operation.definition as AnyOperation;
  const outcome = await run(core, context, () =>
    (definition.handler as Handler<unknown, unknown, unknown, unknown>)(validated.values, context),
  );
  if (outcome.kind === "failure")
    return { status: "failed", error: errorObject(core, outcome.failure) };
  const result = outcome.value instanceof Answer ? outcome.value : new Answer(outcome.value, {});
  return {
    status: result.extras.unchanged === true ? "unchanged" : "written",
    data: result.data as Json,
  };
};

/**
 * A CLI batch (ATIP-0047 2): every item through steps 1-3 first, then each item in order until one fails, an item with
 * an `idempotencyKey` as the single request with that key (2.5). The answer is the batch report: every item written or
 * unchanged, or a stop with `BATCH_INCOMPLETE`.
 */
export const handleBatch = async (
  core: Core,
  catalog: Catalog,
  id: string,
  items: ReadonlyArray<unknown>,
  context: RequestContext = {},
): Promise<Envelope> => {
  const operation = catalog.operations.get(id) as CatalogOperation;
  const input = operation.document["input"] as JsonObject;
  const batchOutput = outputsOf(operation).find((output) => output["batch"] === true);
  if (input["batch"] !== true || batchOutput === undefined)
    return failureEnvelope(
      core,
      id,
      schemaVersionOf(operation),
      failureOf("INPUT_INVALID", {
        message: `${id} takes one input document, not a batch`,
        reason: "BATCH_UNSUPPORTED",
        field: "",
      }),
    );
  const version = schemaVersionOf(operation, true);
  const maxItems = input["maxItems"] as number;
  if (items.length === 0 || items.length > maxItems)
    return failureEnvelope(
      core,
      id,
      version,
      items.length === 0
        ? failureOf("INPUT_INVALID", {
            message: "a batch holds at least one item",
            reason: "EMPTY",
            field: "",
          })
        : failureOf("INPUT_TOO_LARGE", {
            message: `the batch has ${items.length} items, over input.maxItems ${maxItems}`,
            reason: "TOO_MANY_ITEMS",
            field: "",
          }),
    );
  const validated: Array<Validated> = [];
  for (const [index, item] of items.entries()) {
    const checked = validate(catalog, operation, item, context.filled);
    if (checked instanceof ToolFailure)
      return failureEnvelope(core, id, version, underItem(checked, index));
    validated.push(checked);
  }
  const definition = operation.definition as AnyOperation;
  const requests: Array<ContextRequest> = [];
  // every item's identifiers are resolved before any item is authorized
  for (const [index, item] of validated.entries()) {
    const asking = {
      operation: id,
      binding: catalog.binding,
      ...(context.caller === undefined ? {} : { caller: context.caller }),
      request: item.echo,
    };
    const whole = await resolveArguments(core, operation, item, asking, context);
    if (whole instanceof ToolFailure)
      return failureEnvelope(core, id, version, underItem(whole, index));
    validated[index] = whole;
    requests.push(whole === item ? asking : { ...asking, request: whole.echo });
  }
  // every item is authorized before any item runs, as every item is validated: a refused item leaves nothing written
  if (authorizes(core, id))
    for (const [index, item] of validated.entries()) {
      const refused = await authorizeFailure(
        core,
        {
          ...(requests[index] as ContextRequest),
          arguments: item.values as Readonly<Record<string, unknown>>,
        },
        context.defect,
      );
      if (refused !== undefined)
        return failureEnvelope(core, id, version, underItem(refused, index));
    }
  const name = refName(batchOutput["schemaRef"] as string);
  const report: Array<JsonObject> = [];
  const contexts: Array<JsonObject | undefined> = [];
  for (const [index, item] of validated.entries()) {
    const request = requests[index] as ContextRequest;
    hosts.set(request, context);
    const resolved = await resolveContext(core, definition, item, request);
    let result: JsonObject;
    if (resolved instanceof ToolFailure)
      result = { status: "failed", error: errorObject(core, resolved) };
    else {
      contexts.push(resolved);
      const handlerContext: OperationContext<unknown> = {
        ...request,
        ...(resolved === undefined ? {} : { context: resolved }),
        progress: () => {},
        emit: async () => {
          throw new Error(`${id} has no stream output to emit an event on`);
        },
      };
      hosts.set(handlerContext, context);
      result = await runItem(core, catalog, operation, item, handlerContext);
    }
    report.push({ index, ...result });
    if (result["status"] !== "failed") continue;
    for (let rest = index + 1; rest < items.length; rest++)
      report.push({ index: rest, status: "skipped" });
    const skipped = items.length - index - 1;
    const incomplete = failureOf("BATCH_INCOMPLETE", {
      message: `item ${index} of ${items.length} failed (${(result["error"] as JsonObject)["code"] as string}): ${index} written, ${skipped} skipped`,
      field: `/${index}`,
      data: { items: report },
    });
    return withContext(
      failureEnvelope(core, id, version, incomplete, { output: name }),
      shared(contexts),
    );
  }
  return withContext(
    {
      ok: true,
      data: { items: report },
      meta: { ...baseMeta(catalog, id, version), output: name },
    },
    shared(contexts),
  );
};

/**
 * The one context of a batch's items (ATIP-0001 1.6), or `undefined` when an item resolved none or another one. ATIP-0047 2 says nothing of `meta.context` on a batch report, and one `meta` cannot hold several contexts.
 */
const shared = (contexts: ReadonlyArray<JsonObject | undefined>): JsonObject | undefined => {
  const [first] = contexts;
  return first !== undefined &&
    contexts.every((each) => each !== undefined && sortedJson(each) === sortedJson(first))
    ? first
    : undefined;
};
