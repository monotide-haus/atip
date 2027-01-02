/**
 * The transport-free core (ATIP-0024 1.1): `handle({operation, arguments})` resolves the operation in the catalog of a
 * binding, validates the input document against the derived `Input`, the constraints and the validators, reserves an
 * idempotency key, runs the handler, and answers one envelope or a stream of lines ending in one. Preview and commit
 * (ATIP-0041 1), paging and field selection (ATIP-0028 to ATIP-0032), accepted work and monitors (ATIP-0044 1), steps and hints (ATIP-0021) are built here, so every
 * binding answers the same envelope; a binding adds only its framing.
 */
import { Data, type Effect, type Stream } from "effect";
import { type Catalog, type CatalogOperation, expectedAt } from "./catalog.ts";
import { type FailureDetails, type RegistryEntry, type Step, ToolFailure } from "./codes.ts";
import { asSent, isJsonObject, type Json, type JsonObject, pointer } from "./json.ts";
import { type ContextRequest, splitId } from "./operation.ts";
import type { PlanStore } from "./plan-memory.ts";
import { suggest } from "./suggest.ts";

export const CONTRACT = "atip/2";

export const CONTRACT_VERSION = "2.0";

/** A request on any binding (core 1.3): an operation id and its input document. */
export interface Request {
  readonly operation: string;
  readonly arguments?: unknown;
}

/** What a binding tells the core about a request besides the request; `R` is the services of its two functions. */
export interface RequestContext<R = never> {
  /** The authenticated caller: idempotency keys are scoped to it (ATIP-0007 2.1). */
  readonly caller?: string;
  /**
   * The party that reads the answers, as the embedder names it (ATIP-0041 1.6): finer than `caller`, and never taken
   * from the request, its `_meta` included, or from a credential. Without it no plan is remembered.
   */
  readonly session?: string;
  /** Where this request's plans are noted, when not in the tool's store: `runCli` gives the files of `planMemory.directory`. */
  readonly plans?: PlanStore<R>;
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
  readonly progress?: (message: string) => Effect.Effect<void, never, R>;
  /**
   * Receives what the answer does not say: the defect of a handler, a `context` resolver, `authorize` or a store, the
   * `cause` of a `StoreFailure`, or the timeout of `authorize`; and an `UndeclaredFailure` when a handler, `context` resolver, `plan`, `commit` or reconciler fails
   * with a code its operation does not declare, or returns `INTERNAL`. The answer says `INTERNAL` and nothing more (after
   * a reconciler, the operation's `REQUIRED` code), so a binding that logs defects takes the value from here. A defect of
   * this function is dropped; without this function, or when it dies, the message of an `UndeclaredFailure` is written
   * on `console.error`. The `cause` of an `UndeclaredFailure` is the raw failure: written as it is to a log or a trace, it
   * can carry a person's text or a secret, so log `operation`, `code` and `requestId`.
   */
  readonly defect?: (error: unknown) => Effect.Effect<void, never, R>;
}

/**
 * Lets a caller that leaves interrupt `effect`. A request is not interrupted anywhere else: not while a write or a commit
 * makes its effect, nor while its key is reserved or finished.
 */
export type Interruptible = <A, E, R>(effect: Effect.Effect<A, E, R>) => Effect.Effect<A, E, R>;

/** `RequestContext` with what only the package's own bindings have to tell. */
export interface HostContext<R = unknown> extends RequestContext<R> {
  /** How the request's caller may interrupt it, where a binding answers more than the core does; else the core's own. */
  readonly interruptible?: Interruptible;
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

/** The `error` member of a failure envelope (ATIP-0002 1). */
export type ErrorObject = JsonObject & {
  readonly code: string;
  readonly message: string;
  readonly retryable: boolean;
  readonly refused: boolean;
  readonly retryAfter?: number;
  readonly field?: string;
};

/** The `meta` member of an envelope (ATIP-0001 1.5). */
export type EnvelopeMeta = JsonObject & {
  readonly schemaVersion?: string;
  readonly context?: JsonObject;
  readonly next?: ReadonlyArray<Step>;
};

/** A success envelope as the core builds it; `unchanged` is the mark a batch report reads and `handle` takes out. */
export type SuccessEnvelope = JsonObject & {
  readonly ok: true;
  readonly data: Json;
  readonly meta: EnvelopeMeta;
  readonly unchanged?: true;
};

/** A failure envelope as the core builds it. */
export type FailureEnvelope = JsonObject & {
  readonly ok: false;
  readonly error: ErrorObject;
  readonly data?: Json;
  readonly meta: EnvelopeMeta;
};

/** An envelope the core answers with: an `Envelope` whose members are typed. */
export type AnswerEnvelope = SuccessEnvelope | FailureEnvelope;

const isStep = (value: Json): value is Step =>
  isJsonObject(value) &&
  typeof value["operation"] === "string" &&
  isJsonObject(value["arguments"]) &&
  (value["reason"] === undefined || typeof value["reason"] === "string");

const isEnvelopeMeta = (value: Json | undefined): value is EnvelopeMeta =>
  isJsonObject(value) &&
  (value["schemaVersion"] === undefined || typeof value["schemaVersion"] === "string") &&
  (value["context"] === undefined || isJsonObject(value["context"])) &&
  (value["next"] === undefined || (Array.isArray(value["next"]) && value["next"].every(isStep)));

const isErrorObject = (value: Json | undefined): value is ErrorObject =>
  isJsonObject(value) &&
  typeof value["code"] === "string" &&
  typeof value["message"] === "string" &&
  typeof value["retryable"] === "boolean" &&
  typeof value["refused"] === "boolean" &&
  (value["retryAfter"] === undefined || typeof value["retryAfter"] === "number") &&
  (value["field"] === undefined || typeof value["field"] === "string");

const isAnswerEnvelope = (envelope: Envelope): envelope is AnswerEnvelope => {
  if (!isEnvelopeMeta(envelope["meta"])) return false;
  if (envelope["ok"] === true) {
    return (
      Object.hasOwn(envelope, "data") &&
      (envelope["unchanged"] === undefined || envelope["unchanged"] === true)
    );
  }
  if (envelope["ok"] === false) return isErrorObject(envelope["error"]);
  return false;
};

/**
 * An envelope that a `Tool` or a store hands back, with its members typed: the public signatures say a JSON object, and
 * only the core makes these envelopes (a store gives back what `settle` got).
 */
export const built = (envelope: Envelope): AnswerEnvelope => {
  if (!isAnswerEnvelope(envelope)) throw new Error("not an atip/2 envelope");
  return envelope;
};

/** The answer of `handle`: one envelope, or a stream of lines (ATIP-0045 1) whose last line holds the envelope. */
export type Answer_ =
  | { readonly kind: "envelope"; readonly envelope: Envelope }
  | { readonly kind: "stream"; readonly lines: Stream.Stream<JsonObject> };

/** The `Answer_` of the core itself, its envelope typed. */
export type CoreReply =
  | { readonly kind: "envelope"; readonly envelope: AnswerEnvelope }
  | { readonly kind: "stream"; readonly lines: Stream.Stream<JsonObject> };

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

/** What `reserve` found: the key is the request's now, or it is held, with the payload and the outcome of its request. */
export type Reservation<R = never> =
  | { readonly kind: "reserved" }
  | {
      readonly kind: "held";
      readonly fingerprint: string;
      readonly outcome: Effect.Effect<HeldOutcome, StoreFailure, R>;
    };

/**
 * A store that could not do what it was asked: it is down, or its answer did not come. `cause` is what happened. It may
 * quote a query, so it goes to the `defect` hook alone, and the caller gets `INTERNAL`.
 */
export class StoreFailure extends Data.TaggedError("StoreFailure")<{ readonly cause: unknown }> {}

/**
 * Where idempotency keys are kept (ATIP-0043 1), one `IdempotencyRow` per key. A request reserves its key, runs, then
 * finishes it one of three ways: `settle` (a terminal answer), `release` (a refusal: nothing happened, ATIP-0008 2) or
 * `markUnknown` (it broke after its work may have started, or a claim of an unknown key learned no more). Every way out
 * of `in-flight` gives the requests waiting on the key their `HeldOutcome`: none waits forever. A repeat of an `unknown`
 * key `claim`s it back to `in-flight` before it reconciles or runs the work again, so that one repeat does so at a time,
 * and the others wait on it as on any key in flight. A store shared by processes keeps the rows where all of them see them, reserves and claims
 * atomically (a unique row per `scope`), and lets a waiter learn the outcome by watching the row; it takes a row whose
 * process died in flight for `unknown`, since that request's work may have started.
 *
 * Each method runs inside the request that needs it: under its span, with the services `R` the host provided to it. A
 * caller that leaves interrupts the wait on `outcome` and nothing else here, so that no row stays `in-flight` for a
 * request that is gone. A defect, or a method that interrupts itself, is answered and reported as a `StoreFailure` is.
 */
export interface IdempotencyStore<R = never> {
  /**
   * Reserves `scope` for `fingerprint` atomically (step 2): `reserved` when no row holds it (a new `in-flight` row),
   * otherwise the fingerprint of the row and its outcome, pending while it is `in-flight`.
   */
  readonly reserve: (
    scope: string,
    fingerprint: string,
  ) => Effect.Effect<Reservation<R>, StoreFailure, R>;
  /**
   * Turns the `unknown` row of `scope` back to `in-flight` for the caller, atomically: `true` for exactly one caller,
   * which then reconciles or runs the work again and finishes the row; `false` when the row is not `unknown` (another
   * caller claimed it).
   */
  readonly claim: (scope: string) => Effect.Effect<boolean, StoreFailure, R>;
  /** The row of `scope` becomes `settled` with `answer`. */
  readonly settle: (scope: string, answer: Envelope) => Effect.Effect<void, StoreFailure, R>;
  /** The row of `scope` goes: its request refused, so nothing happened. */
  readonly release: (scope: string) => Effect.Effect<void, StoreFailure, R>;
  /**
   * The row of `scope` becomes `unknown`: its request broke after its work may have started, or a claim found no more. Only an
   * `in-flight` row changes: a `settle` that failed may still have stored its answer, which this must keep.
   */
  readonly markUnknown: (scope: string) => Effect.Effect<void, StoreFailure, R>;
}

/**
 * What `authorize` is asked, once the input document passed validation and before any code of the operation runs: the
 * request of the operation's `context` resolver plus the validated arguments.
 */
export interface AuthorizeRequest extends ContextRequest {
  /** The handler's arguments: the input schema's decoded document with its defaults filled, not the document as given (`request`). */
  readonly arguments: Readonly<Record<string, unknown>>;
}

/**
 * A tool's `authorize` hook: it succeeds to let the request proceed, and fails with what refuses it (a defined error's
 * `fail(...)`).
 */
export type Authorize<R = never> = (
  request: AuthorizeRequest,
) => Effect.Effect<void, ToolFailure, R>;

/** The `authorize` hook with its timeout (ms; none when omitted) and whether the discovery builtins are passed to it. */
export interface Authorization<R = unknown> {
  readonly check: Authorize<R>;
  readonly timeout?: number;
  readonly discovery: boolean;
}

/**
 * The core of one tool: its CLI catalog, the registries and the stores it needs. Which services the stores and the hook
 * need is in the type of the `Tool`.
 */
export interface Core<R = unknown> {
  readonly catalog: Catalog<R>;
  readonly registry: ReadonlyMap<string, RegistryEntry>;
  readonly idempotency?: IdempotencyStore<R>;
  readonly authorization?: Authorization<R>;
  /** Where plans are noted (ATIP-0041 1.6), of a tool with an operation that declares `planMemory`. */
  readonly plans?: PlanStore<R>;
}

export const baseMeta = (
  catalog: Catalog,
  operation: string | undefined,
  schemaVersion: string,
): EnvelopeMeta => ({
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
 * registered under its code, an item of `details` by its own, `retryAfter` only on a retryable code.
 */
export const errorObject = (core: Core, failure: ToolFailure): ErrorObject => {
  const entry = core.registry.get(failure.code) ?? core.registry.get("INTERNAL");
  if (entry === undefined) throw new Error("the registry has no INTERNAL code");
  const details = failure.details;
  const registered = (under: RegistryEntry | undefined, reason: string | undefined) =>
    reason !== undefined && (under?.reasons ?? []).some((row) => row.reason === reason)
      ? reason
      : undefined;
  const reason = registered(entry, details.reason);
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
    ...(details.hint === undefined ? {} : { hint: details.hint }),
    ...(details.details === undefined
      ? {}
      : {
          details: details.details.map((detail) => {
            const own = registered(core.registry.get(detail.code), detail.reason);
            return {
              code: detail.code,
              ...(own === undefined ? {} : { reason: own }),
              message: detail.message,
              ...(detail.field === undefined ? {} : { field: detail.field }),
              ...(detail.hint === undefined ? {} : { hint: detail.hint }),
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
): FailureEnvelope => {
  const error = errorObject(core, failure);
  const { refused } = error;
  const details = failure.details;
  const next = [...(extra.next ?? []), ...(details.next ?? [])];
  return {
    ok: false,
    error,
    ...(refused || details.data === undefined ? {} : { data: asSent(details.data) }),
    meta: {
      ...baseMeta(core.catalog, operation, schemaVersion),
      ...(refused || details.data === undefined || extra.output === undefined
        ? {}
        : { output: extra.output }),
      ...(refused || details.work === undefined ? {} : { work: details.work }),
      ...(details.warnings === undefined || details.warnings.length === 0
        ? {}
        : { warnings: details.warnings }),
      ...(next.length === 0 ? {} : { next: next }),
    },
  };
};

/** One envelope as the answer of `handle`. */
export const single = (envelope: AnswerEnvelope): CoreReply => ({ kind: "envelope", envelope });

/** `envelope` with `meta.context` (ATIP-0001 1.6) when the operation's resolver gave one. */
export const withContext = (
  envelope: AnswerEnvelope,
  context: JsonObject | undefined,
): AnswerEnvelope =>
  context === undefined ? envelope : { ...envelope, meta: { ...envelope.meta, context } };

/**
 * The failure of a request that names no operation of the catalog (ATIP-0018 1.2): nothing or a collection is
 * `OPERATION_REQUIRED`, anything else `OPERATION_NOT_FOUND`; `expected` lists the ids valid where it stopped.
 */
export const unresolved = (core: Core, catalog: Catalog, id: string): FailureEnvelope => {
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
  const known =
    collection !== undefined && catalog.collections.has(collection) ? collection : undefined;
  const expected = expectedAt(catalog, known === undefined ? undefined : id);
  return failureEnvelope(
    core,
    undefined,
    "1.0",
    failureOf("OPERATION_NOT_FOUND", {
      message:
        known === undefined
          ? "no operation or collection has this id"
          : "no operation of the collection has this id",
      expected,
      suggestions: suggest(id, expected),
      hint:
        known === undefined
          ? {
              text: "the schema operation lists the operations",
              operation: "schema",
              arguments: {},
            }
          : {
              text: "the schema operation lists the operations of the collection",
              operation: "schema",
              arguments: { collection: known },
            },
    }),
  );
};

/** A document that passed steps 1-3 of ATIP-0024 1.1. */
export interface Validated {
  /** The handler's arguments: the input schema's decoded document, with its defaults. */
  readonly values: Readonly<Record<string, unknown>>;
  /** The arguments as given (no defaults): what a step that repeats the request carries. */
  readonly echo: JsonObject;
  /** The idempotency key an MCP server gave this request (ATIP-0043 1 step 9): no argument of it, so no step repeats it. */
  readonly key?: string;
}

/** The version of the output a request answers with (ATIP-0001 1.7): the batch output's, else the first other one's. */
export const schemaVersionOf = (operation: CatalogOperation, batch = false): string => {
  if (operation.version !== undefined) return operation.version;
  const output = operation.document.outputs.find(
    (candidate) => (candidate.batch === true) === batch,
  );
  return output?.schemaVersion ?? "1.0";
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

/** The failure of an input of `bytes` bytes over the operation's `input.maxBytes` (ATIP-0019 6.1); `undefined` within it. */
export const tooLarge = (
  core: Core,
  operation: CatalogOperation,
  bytes: number,
): FailureEnvelope | undefined => {
  const max = operation.document.input.maxBytes;
  if (bytes <= max) return undefined;
  return failureEnvelope(
    core,
    operation.document.operation,
    schemaVersionOf(operation),
    failureOf("INPUT_TOO_LARGE", {
      message: `the input is ${bytes} bytes, over input.maxBytes ${max}`,
      reason: "TOO_MANY_BYTES",
      field: "",
    }),
  );
};
