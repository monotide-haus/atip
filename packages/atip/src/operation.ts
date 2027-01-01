/**
 * Declaring an operation (ATIP-0018 1, ATIP-0019 1, ATIP-0022 5): `defineOperation` takes the operation id, the input (one member per named
 * argument, a zod object or an Effect Schema struct, D51), the effect and idempotency, the outputs and the errors, and
 * the handler. The argument objects of the catalog are derived from the input's members in `schemas.ts`; the helpers
 * for reserved, shared, `path` and `json` arguments are in `zod.ts` and `effect.ts`.
 */
import type { Effect } from "effect";
import {
  type AnyDefinedError,
  type CoreFailure,
  conditionOf,
  type FailureOf,
  isCoreCode,
  type Step,
  type Warning,
  type WorkState,
} from "./codes.ts";
import type { FieldsDeclaration } from "./fields.ts";
import type { Json, JsonObject, JsonSchema } from "./json.ts";
import type { Included } from "./wire/index.ts";
import {
  type ArgumentsOf,
  type DataOf,
  IDEMPOTENCY_KEY_PATTERN,
  type InputSchema,
  type OutputSchema,
} from "./schema-adapter.ts";
import { inputNames } from "./adapters.ts";

/** One word of an operation id: a collection name or a verb (ATIP-0018 1.1). */
export const WORD = /^[a-z][a-z0-9]*(-[a-z0-9]+)*$/;

/** Whether `word` is a word of ATIP-0018 1.1: lowercase kebab, at most 64 characters. */
export const isWord = (word: string): boolean => WORD.test(word) && word.length <= 64;

/** The id grammar (ATIP-0018 1.1): `[collection "."] verb`. */
export const OPERATION_ID = /^[a-z][a-z0-9]*(-[a-z0-9]+)*(\.[a-z][a-z0-9]*(-[a-z0-9]+)*)?$/;

/** The five standard verbs (ATIP-0018 1.5). */
export const STANDARD_VERBS: ReadonlyArray<string> = ["list", "get", "create", "update", "delete"];

/** An operation id's collection (absent on a root operation) and verb. */
export const splitId = (id: string): { readonly collection?: string; readonly verb: string } => {
  const dot = id.indexOf(".");
  return dot < 0 ? { verb: id } : { collection: id.slice(0, dot), verb: id.slice(dot + 1) };
};

/** The pattern of the reserved arguments `id` and `parent` (ATIP-0018 1.4): RFC 3986 unreserved characters, `:` and `@`. */
export const ID_PATTERN = "^[A-Za-z0-9._~:@-]+$";

export type Effect_ = "read" | "write" | "destructive";
export type Idempotency = "replay-safe" | "content-keyed" | "appends" | "once";
export type ValueType = "boolean" | "integer" | "number" | "string" | "enum" | "path" | "json";

/** The `cli` member of an argument (ATIP-0033 3). */
export type CliFacts = {
  readonly position?: number;
  readonly variadic?: boolean;
  readonly short?: string;
  readonly valueName?: string;
  readonly env?: string;
  readonly commaList?: boolean;
  readonly count?: boolean;
};

/** An argument object of the catalog (ATIP-0019 5.1), members at their default omitted. */
export type ArgumentDocument = {
  readonly name: string;
  readonly valueType?: Exclude<ValueType, "string">;
  readonly possibleValues?: ReadonlyArray<string>;
  readonly required?: true;
  readonly repeatable?: true;
  readonly default?: Json;
  readonly defaultNote?: string;
  readonly domain?: JsonObject;
  readonly help: string;
  readonly cli?: CliFacts;
};

/**
 * The reserved arguments and their fixed shapes (ATIP-0019 4.1); `control` marks the six control arguments (ATIP-0019 4.2). A
 * reserved argument named by string derives its `Input` property from this row: `limit` and `idempotencyKey` carry a
 * domain. An out-of-domain `idempotencyKey` is `INPUT_INVALID`; an empty `planDigest` or `cursor` reaches the core, which
 * answers `PLAN_STALE` or `CURSOR_INVALID` (ATIP-0019 4.1).
 */
export const RESERVED: Readonly<
  Record<
    string,
    {
      readonly valueType: ValueType;
      readonly repeatable?: true;
      readonly domain?: JsonObject;
      readonly control: boolean;
    }
  >
> = {
  id: { valueType: "string", domain: { pattern: ID_PATTERN }, control: false },
  parent: { valueType: "string", domain: { pattern: ID_PATTERN }, control: false },
  where: { valueType: "json", control: false },
  sort: { valueType: "string", repeatable: true, control: false },
  include: { valueType: "json", control: false },
  commit: { valueType: "boolean", control: true },
  planDigest: { valueType: "string", control: true },
  limit: { valueType: "integer", domain: { minimum: 1 }, control: true },
  cursor: { valueType: "string", control: true },
  all: { valueType: "boolean", control: true },
  fields: { valueType: "string", repeatable: true, control: true },
  dryRun: { valueType: "boolean", control: false },
  idempotencyKey: {
    valueType: "string",
    domain: { pattern: IDEMPOTENCY_KEY_PATTERN },
    control: false,
  },
  wait: { valueType: "boolean", control: false },
  timeout: { valueType: "string", control: false },
};

export const CONTROL_ARGUMENTS = [
  "commit",
  "planDigest",
  "limit",
  "cursor",
  "all",
  "fields",
] as const;

/** The argument object a reserved argument named by string stands for (no `help`: ATIP-0019 3.1). */
export const reservedDocument = (name: string): Omit<ArgumentDocument, "help"> => {
  const row = RESERVED[name];
  if (row === undefined) throw new Error(`${name} is no reserved argument`);
  return {
    name,
    ...(row.valueType === "string" ? {} : { valueType: row.valueType }),
    ...(row.repeatable ? { repeatable: true as const } : {}),
    ...(row.domain === undefined ? {} : { domain: row.domain }),
  };
};

// ---------------------------------------------------------------------------------------------------- outputs

/** A report output (ATIP-0022 5.3). */
export interface ReportOutput<S extends OutputSchema = OutputSchema> {
  readonly kind: "report";
  readonly name: string;
  readonly schema: S;
  readonly schemaVersion?: string;
  readonly when?: string;
  readonly fields?: FieldsDeclaration;
}

/** A stream output (ATIP-0045 1): the `end` result's schema and the schema of each event. */
export interface StreamOutput<
  S extends OutputSchema = OutputSchema,
  V extends OutputSchema = OutputSchema,
> {
  readonly kind: "stream";
  readonly name: string;
  readonly schema: S;
  readonly eventName: string;
  readonly event: V;
  readonly schemaVersion?: string;
  readonly when?: string;
}

/** An artifact output (ATIP-0022 5.3): raw bytes of `mediaType` in CLI text mode, `data` of `schema` in JSON mode. */
export interface ArtifactOutput<S extends OutputSchema = OutputSchema> {
  readonly kind: "artifact";
  readonly name: string;
  readonly schema: S;
  readonly mediaType: string;
  readonly schemaVersion?: string;
  readonly when?: string;
}

export type AnyOutput = ReportOutput | StreamOutput | ArtifactOutput;

interface OutputOptions {
  readonly schemaVersion?: string;
  readonly when?: string;
}

export const report = <S extends OutputSchema>(
  name: string,
  schema: S,
  options: OutputOptions & { readonly fields?: FieldsDeclaration } = {},
): ReportOutput<S> => ({ kind: "report", name, schema, ...options });

export const stream = <S extends OutputSchema, V extends OutputSchema>(
  name: string,
  schema: S,
  eventName: string,
  event: V,
  options: OutputOptions = {},
): StreamOutput<S, V> => ({ kind: "stream", name, schema, eventName, event, ...options });

export const artifact = <S extends OutputSchema>(
  name: string,
  mediaType: string,
  schema: S,
  options: OutputOptions = {},
): ArtifactOutput<S> => ({ kind: "artifact", name, schema, mediaType, ...options });

/** The data type of a list of outputs. */
export type OutputData<O extends ReadonlyArray<AnyOutput>> = DataOf<O[number]["schema"]>;
/** The event type of a list of outputs. */
export type EventData<O extends ReadonlyArray<AnyOutput>> =
  Extract<O[number], StreamOutput> extends StreamOutput<OutputSchema, infer V> ? DataOf<V> : never;

// ---------------------------------------------------------------------------------------------------- constraints

/** A stateless relation between arguments (ATIP-0023 1.1). */
export type Constraint =
  | {
      readonly rule: "atLeastOne" | "exactlyOne" | "atMostOne";
      readonly names: ReadonlyArray<string>;
      readonly code?: string;
      readonly help?: string;
    }
  | {
      readonly rule: "requires";
      readonly if: { readonly name: string; readonly in?: ReadonlyArray<Json> };
      readonly require: ReadonlyArray<string>;
      readonly code?: string;
      readonly help?: string;
    }
  | {
      readonly rule: "forbids";
      readonly if: { readonly name: string; readonly in?: ReadonlyArray<Json> };
      readonly forbid: ReadonlyArray<string>;
      readonly code?: string;
      readonly help?: string;
    };

/** The arguments a constraint speaks of. */
export const namedBy = (constraint: Constraint): ReadonlyArray<string> => {
  switch (constraint.rule) {
    case "requires":
      return [constraint.if.name, ...constraint.require];
    case "forbids":
      return [constraint.if.name, ...constraint.forbid];
    default:
      return constraint.names;
  }
};

const group =
  (rule: "atLeastOne" | "exactlyOne" | "atMostOne") =>
  (...names: ReadonlyArray<string>): Constraint => ({ rule, names });
export const atLeastOne = group("atLeastOne");
export const exactlyOne = group("exactlyOne");
export const atMostOne = group("atMostOne");
export const requires = (
  name: string,
  require: ReadonlyArray<string>,
  values?: ReadonlyArray<Json>,
): Constraint => ({
  rule: "requires",
  if: values === undefined ? { name } : { name, in: values },
  require,
});
export const forbids = (
  name: string,
  forbid: ReadonlyArray<string>,
  values?: ReadonlyArray<Json>,
): Constraint => ({
  rule: "forbids",
  if: values === undefined ? { name } : { name, in: values },
  forbid,
});

/**
 * A validator (ATIP-0023 1.1): a stateless check outside domains and constraints, with its registered refusal code.
 * `check` returns nothing for a valid document, or the refusal's reason, message and field (default the first named
 * argument). `rejects` are input documents it refuses, for the `schemas` answer.
 */
export interface Validator<Args> {
  readonly arguments: ReadonlyArray<string>;
  readonly error: AnyDefinedError;
  readonly description: string;
  readonly rejects: ReadonlyArray<JsonObject>;
  readonly check: (
    args: Args,
  ) => { readonly message: string; readonly reason?: string; readonly field?: string } | undefined;
}

// ---------------------------------------------------------------------------------------------------- answers

/** What an answer says besides `data` (ATIP-0001 1.5), for `answer(data, extras)`. */
export interface AnswerExtras {
  readonly next?: ReadonlyArray<Step>;
  readonly warnings?: ReadonlyArray<Warning>;
  /** A paged answer (ATIP-0028 1): on 2.0 the step to the next page is added from `nextCursor`; on 2.1 `nextCursor` carries it alone. */
  readonly page?: {
    readonly returned: number;
    readonly nextCursor?: string;
    readonly total?: number;
  };
  /**
   * Accepted work (ATIP-0044 1.1) or a monitor's work (ATIP-0044 1.2), with its RFC 3339 `createdAt` and `updatedAt`; a start answer's
   * state is always `working`.
   */
  readonly work?: {
    readonly id: string;
    readonly state?: WorkState;
    readonly createdAt: string;
    readonly updatedAt: string;
  };
  readonly truncated?: {
    readonly path: string;
    readonly kept: number;
    readonly total?: number;
    readonly bytes?: number;
    readonly maxBytes?: number;
  };
  /** Cut included `many: true` relation arrays (`2.1`, ATIP-0032 2.2), in record then `query.relations` order. */
  readonly included?: ReadonlyArray<Included>;
  readonly coverage?: Json;
  /** The output `data` follows when the operation declares several (ATIP-0001 1.5 `output`). */
  readonly output?: string;
  /** In a CLI batch: the item changed nothing (`status: "unchanged"`). */
  readonly unchanged?: boolean;
}

/** A handler's answer with more than `data`. */
export class Answer<D = unknown> {
  constructor(
    readonly data: D,
    readonly extras: AnswerExtras,
  ) {}
}

/** `data` with `meta` members: next steps, warnings, a page, accepted work. */
export const answer = <D>(data: D, extras: AnswerExtras = {}): Answer<D> =>
  new Answer(data, extras);

// ---------------------------------------------------------------------------------------------------- handlers

/** Optional metadata passed alongside a streamed `event` item (ATIP-0045 1.1). */
export interface EmitOptions {
  /** Optional single-line event identifier for resumable streams (emitted as SSE `id:` on HTTP). */
  readonly id?: string | undefined;
}

/** The call an operation answers: what its code is given as `call`, besides the `input`. */
export interface OperationContext<Event = never> {
  readonly operation: string;
  readonly binding: "cli" | "http" | "mcp";
  /** The authenticated caller, when the binding has one. */
  readonly caller?: string;
  /** The arguments as the request gave them (no defaults filled), not the `input`: what a step that repeats the request carries. */
  readonly request: JsonObject;
  /** What the operation's `context` resolver returned for this request (ATIP-0001 1.6): the answer's `meta.context`. */
  readonly context?: JsonObject;
  /**
   * Reports how a wait on accepted work goes, such as the work's state each time it changes (ATIP-0054 2.1): MCP
   * sends each report as a `notifications/progress` when the caller gave a `progressToken`; the CLI and HTTP drop it.
   */
  readonly progress: (message: string) => Effect.Effect<void>;
  /**
   * Emits one stream `event` (ATIP-0045 1). On an operation without a stream output, or with an `id` no event can have,
   * it is a defect.
   */
  readonly emit: (event: Event, options?: EmitOptions) => Effect.Effect<void>;
}

/** The call before the handler runs, as `context` and `resolve` see it. */
export type ContextRequest = Pick<OperationContext, "operation" | "binding" | "caller" | "request">;

/** What a handler is given: one object, whose members are taken by name. */
export interface Asked<Input, Event = never> {
  /** Who calls what, on which binding, and what the code may tell the caller while it runs. */
  readonly call: OperationContext<Event>;
  /** The arguments the input schema decoded, with its defaults filled. */
  readonly input: Input;
}

/** What `context` and `resolve` are given: the `input`, and the `call` before the handler runs. */
export interface AskedEarly<Input> {
  readonly call: ContextRequest;
  readonly input: Input;
}

/** The code of an operation that is not destructive. `R` is the services it needs, which the host provides per request. */
export type Handler<Input, D, F, Event = never, R = never> = (
  asked: Asked<Input, Event>,
) => Effect.Effect<D | Answer<D>, F, R>;

/** What a `commit` is given: what its `plan` was given, and the `plan` that was previewed. */
export interface AskedCommit<Input, D> extends Asked<Input> {
  readonly plan: Plan<D>;
}

/** A destructive report without the members the package sets: `committed`, `planDigest` and, in a plan, `effects`. */
type Unset<D, K extends string> = D extends object ? Omit<D, K> : D;

/** A destructive operation's plan (ATIP-0041 1): what a commit would do, computed without any effect. */
export interface Plan<D> {
  /** The report of the preview without `committed`, `planDigest` and `effects`, which the package adds. */
  readonly data: Unset<D, "committed" | "planDigest" | "effects">;
  readonly effects: ReadonlyArray<JsonObject>;
  /** A digest a remote backend computed; absent, the package computes it over the plan and the arguments but the key. */
  readonly digest?: string;
  /** The message of `PLAN_STALE` when this plan's digest is not the one committed. */
  readonly staleMessage?: string;
}

/**
 * A destructive operation's two halves: `plan` makes no effect; `commit` carries out the plan that was previewed and
 * answers the report without `committed` and `planDigest`, which the package sets.
 */
export interface DestructiveHandler<Input, D, F, RPlan = never, RCommit = RPlan> {
  readonly plan: (asked: Asked<Input>) => Effect.Effect<Plan<D>, F, RPlan>;
  readonly commit: (
    asked: AskedCommit<Input, D>,
  ) => Effect.Effect<
    Unset<D, "committed" | "planDigest"> | Answer<Unset<D, "committed" | "planDigest">>,
    F,
    RCommit
  >;
}

/**
 * What a reconciler finds out about a request whose outcome is unknown (ATIP-0043 1 step 5), from the system that holds
 * the effect: the work was `done` (its data, as the handler would have answered it), it did `not-started`, or it is
 * still `unknown`.
 */
export type Reconciled<D> =
  | { readonly outcome: "done"; readonly data: D | Answer<D> }
  | { readonly outcome: "not-started" }
  | { readonly outcome: "unknown" };

/**
 * How an operation that takes `idempotencyKey` answers a repeat of a key whose first request ended with an unknown
 * outcome (ATIP-0043 1 step 5): the handler broke after it was entered, or failed with a code the operation does not
 * declare, so the work may have started.
 *
 * - `reconcile` asks the system that holds the effect. `done` settles the key with that answer; `not-started` frees the
 *   key and the repeat runs the work; `unknown`, a defect, a returned `INTERNAL`, a code the operation does not declare,
 *   or no `reconcile` refuses with `error`. A declared failure that ran (`refused: false`) settles the key with it; a
 *   declared refusal answers the repeat and keeps the key unknown.
 * - `error` is the tool's registered code whose condition is `REQUIRED` (such as `RECONCILIATION_REQUIRED`): the refusal
 *   of a repeat while the outcome stays unknown. The key stays reserved.
 * - `inspect` is the durable inspection step that refusal names (`hint` and `meta.next`): a `read` operation of the
 *   tool where a caller or a person sees whether the work happened.
 *
 * The package keeps the key reserved, so no repeat of it starts the work again. Whether a request under another key is
 * "the same work" (ATIP-0043 1 step 5) is a fact of the system that holds the effect, not of the key store: the handler
 * checks that system (a deployment already recorded for the environment) before it starts work under a new key.
 */
export interface Reconciliation<Input, D, F, R = never> {
  readonly error: AnyDefinedError;
  readonly inspect: (input: Input) => Step;
  readonly reconcile?: (asked: Asked<Input>) => Effect.Effect<Reconciled<D>, F, R>;
}

// ---------------------------------------------------------------------------------------------------- operations

export interface OperationSpec<
  I extends InputSchema,
  O extends ReadonlyArray<AnyOutput>,
  E extends AnyDefinedError,
  RContext = never,
  RResolve = RContext,
  RReconcile = RContext,
> {
  /** The operation id, `[collection "."] verb` (ATIP-0018 1.1): `members.get`, `members.tag`, `lint`. */
  readonly operation: string;
  readonly summary: string;
  readonly effect: Effect_;
  /** What an action acts on (ATIP-0018 1.5): required on an action of a collection, absent on a standard verb or a root operation. */
  readonly on?: "collection" | "item";
  /** Required for `write` and `destructive` (ATIP-0008 3). */
  readonly idempotency?: Idempotency;
  readonly effectNote?: string;
  /**
   * The tool keeps the plan it last showed a party, which may then commit without `planDigest` (ATIP-0041 1.6); a
   * `destructive` operation only, and the tool declares contract `2.1`. `directory` is where a CLI keeps the notes, in
   * the tool's own state or under a repository's `.git/`; `runCli` needs it. `.git/…` lies in the git directory of the
   * repository around the working directory; `~` is not expanded and is refused.
   */
  readonly planMemory?: { readonly directory?: string };
  /** Accepted work (ATIP-0044 1.1): the monitor and the reason of the step that waits on it. */
  readonly async?: { readonly monitor: string; readonly reason?: string };
  readonly input: I;
  readonly constraints?: ReadonlyArray<Constraint>;
  readonly validators?: ReadonlyArray<Validator<ArgumentsOf<I>>>;
  readonly errors?: ReadonlyArray<E>;
  readonly outputs: O;
  /** Named schemas the output schemas refer to as `#/schemas/<Name>` (JSON Schema outputs). */
  readonly schemas?: Readonly<Record<string, JsonSchema>>;
  /** A CLI batch (ATIP-0047 2): its report output and the most items one batch takes. */
  readonly batch?: {
    readonly name: string;
    readonly schema: OutputSchema;
    readonly when?: string;
    readonly maxItems: number;
  };
  /** `input.maxBytes` (ATIP-0022 5.1), default 65536. */
  readonly maxBytes?: number;
  readonly examples: ReadonlyArray<JsonObject>;
  /** `x-` members of the operation document (ATIP-0004 3.1). */
  readonly extensions?: Readonly<Record<`x-${string}`, Json>>;
  /** CLI text mode (ATIP-0010 1): `data` for a person; default indented JSON. An artifact returns its bytes. */
  readonly text?: (data: OutputData<O>) => string | Uint8Array;
  /**
   * The request's context (ATIP-0001 1.6): the values of the context arguments the operation uses, given or resolved from
   * the environment or the workspace, under their camelCase names. It runs after validation and before an
   * `idempotencyKey` is reserved (ATIP-0024 1.1 step 4). Its result is `meta.context` on every answer of the operation and
   * `call.context` in the handler, and is part of a key's scope (ATIP-0043 1 step 1): one key in two contexts is two
   * keys. A failure refuses the request before the handler runs. Only a resolver gives an answer `meta.context`.
   */
  readonly context?: (
    asked: AskedEarly<ArgumentsOf<I>>,
  ) => Effect.Effect<JsonObject, FailureOf<E> | CoreFailure, RContext>;
  /**
   * Gives an argument that takes an identifier's digits (ATIP-0056) its whole value, with `matchShort`. It runs at step 4
   * of ATIP-0024 1.1, after validation and authentication and before everything else: `authorize`, `context`, the key,
   * the plan digest, every step and the handler see what it answers. It MUST look only among what `call.caller` may
   * see, since `authorize` has not yet said whether the caller may act. It answers the arguments; digits that fit several
   * things are its `INPUT_INVALID`, reason `INVALID_VALUE`, with `expected`, and digits that fit none stay, so that the
   * handler answers as for an unknown identifier.
   */
  readonly resolve?: (
    asked: AskedEarly<ArgumentsOf<I>>,
    // an `object`, not `ArgumentsOf<I>`: a spec spread from a base with a looser input must stay assignable
  ) => Effect.Effect<object, FailureOf<E> | CoreFailure, RResolve>;
  /**
   * A repeat of a key whose first request ended with an unknown outcome (ATIP-0043 1 step 5). Required of an operation
   * that takes `idempotencyKey` unless it is `replay-safe` (or `read`): such an operation needs no reconciler, because
   * running it again is safe, and a repeat after an unknown outcome runs it again.
   */
  readonly reconciliation?: Reconciliation<
    ArgumentsOf<I>,
    OutputData<O>,
    FailureOf<E> | CoreFailure,
    RReconcile
  >;
}

/** A defined operation; `R` is the services its code needs. */
export interface Operation<
  I extends InputSchema = InputSchema,
  O extends ReadonlyArray<AnyOutput> = ReadonlyArray<AnyOutput>,
  E extends AnyDefinedError = AnyDefinedError,
  R = never,
> {
  readonly spec: OperationSpec<I, O, E, R>;
  readonly handler:
    | Handler<ArgumentsOf<I>, OutputData<O>, FailureOf<E> | CoreFailure, EventData<O>, R>
    | DestructiveHandler<ArgumentsOf<I>, OutputData<O>, FailureOf<E> | CoreFailure, R>;
}

/** The one handler of an operation that is not destructive; throws for a `{ plan, commit }`. */
export const singleHandlerOf = <R>(definition: AnyOperation<R>) => {
  const { handler, spec } = definition;
  if (typeof handler !== "function")
    throw new Error(`${spec.operation}: a destructive operation has no single handler`);
  return handler;
};

/** The two halves of a destructive operation; throws for a single handler. */
export const destructiveHandlerOf = <R>(definition: AnyOperation<R>) => {
  const { handler, spec } = definition;
  if (typeof handler === "function")
    throw new Error(`${spec.operation}: only a destructive operation has { plan, commit }`);
  return handler;
};

/** An operation of any input, outputs and errors, whose code needs the services `R`. */
export type AnyOperation<R = never> = Operation<any, any, any, R>;

// `NoInfer`: the services are those of the code given, not what the place the operation stands in would allow
/**
 * One operation (ATIP-0018 1, ATIP-0019 1, ATIP-0022 5). A `destructive` operation takes `{ plan, commit }`; any other takes one handler.
 * The handler's error channel is the declared errors' failures and the core codes' (`CoreErrors`). The operation answers a
 * code only when it lists it in `errors`, its validators, constraints or reconciliation, or implies it (ATIP-0022 5.2); any
 * other, and a returned `INTERNAL`, is answered `INTERNAL` and reported as an `UndeclaredFailure`. The services its code
 * needs are the operation's, and those of the tool that serves it.
 */
export function defineOperation<
  const I extends InputSchema,
  const O extends ReadonlyArray<AnyOutput>,
  E extends AnyDefinedError = never,
  RContext = never,
  RResolve = never,
  RReconcile = never,
  RPlan = never,
  RCommit = never,
>(
  spec: OperationSpec<I, O, E, RContext, RResolve, RReconcile> & {
    readonly effect: "destructive";
  },
  handler: DestructiveHandler<
    ArgumentsOf<I>,
    OutputData<O>,
    FailureOf<E> | CoreFailure,
    RPlan,
    RCommit
  >,
): Operation<I, O, E, NoInfer<RContext | RResolve | RReconcile | RPlan | RCommit>>;
export function defineOperation<
  const I extends InputSchema,
  const O extends ReadonlyArray<AnyOutput>,
  E extends AnyDefinedError = never,
  RContext = never,
  RResolve = never,
  RReconcile = never,
  R = never,
>(
  spec: OperationSpec<I, O, E, RContext, RResolve, RReconcile> & {
    readonly effect: "read" | "write";
  },
  handler: Handler<ArgumentsOf<I>, OutputData<O>, FailureOf<E> | CoreFailure, EventData<O>, R>,
): Operation<I, O, E, NoInfer<RContext | RResolve | RReconcile | R>>;
export function defineOperation<
  const I extends InputSchema,
  const O extends ReadonlyArray<AnyOutput>,
  E extends AnyDefinedError = never,
  R = never,
>(
  spec: OperationSpec<I, O, E, R>,
  handler:
    | Handler<ArgumentsOf<I>, OutputData<O>, FailureOf<E> | CoreFailure, EventData<O>, R>
    | DestructiveHandler<ArgumentsOf<I>, OutputData<O>, FailureOf<E> | CoreFailure, R>,
): Operation<I, O, E, R> {
  const id = spec.operation;
  if (!OPERATION_ID.test(id) || id.length > 64)
    throw new Error(
      `${id}: an operation id is [collection "."] verb, kebab-case words, at most 64 characters (ATIP-0018 1.1)`,
    );
  const { collection, verb } = splitId(id);
  if (id === "schema" || id === "skills" || collection === "schema" || collection === "skills")
    throw new Error(
      `${id}: schema and skills are the package's own operation and collection (ATIP-0018 1.3 R5)`,
    );
  if (id === "atip" || collection === "atip")
    throw new Error(
      `${id}: no operation is named atip and none is in a collection named atip: the components atip.* of the derived OpenAPI document are the contract's (ATIP-0052 1.1 item 5)`,
    );
  const standard = collection !== undefined && STANDARD_VERBS.includes(verb);
  if (collection === undefined || standard) {
    if (spec.on !== undefined)
      throw new Error(`${id}: on is declared only by an action of a collection (ATIP-0018 1.5)`);
  } else if (spec.on !== "collection" && spec.on !== "item")
    throw new Error(
      `${id}: an action of a collection declares on: "collection" or on: "item" (ATIP-0018 1.5)`,
    );
  if (standard) {
    const allowed: Readonly<Record<string, ReadonlyArray<Effect_>>> = {
      list: ["read"],
      get: ["read"],
      create: ["write"],
      update: ["write", "destructive"],
      delete: ["write", "destructive"],
    };
    if (!(allowed[verb] ?? []).includes(spec.effect))
      throw new Error(`${id}: ${verb} is ${(allowed[verb] ?? []).join(" or ")} (ATIP-0018 1.5)`);
    if (verb === "delete" && spec.idempotency === "appends")
      throw new Error(`${id}: a delete is never appends (ATIP-0008 3)`);
  }
  if ((spec.effect === "read") !== (spec.idempotency === undefined))
    throw new Error(
      `${id}: idempotency is declared exactly by write and destructive operations (ATIP-0008 3)`,
    );
  if ((spec.effect === "destructive") !== (typeof handler === "object"))
    throw new Error(`${id}: a destructive operation takes { plan, commit }, any other one handler`);
  const names = inputNames(spec.input);
  if (spec.effect === "destructive" && (!names.includes("commit") || !names.includes("planDigest")))
    throw new Error(`${id}: a destructive operation takes commit and planDigest (ATIP-0041 1.1)`);
  if (names.includes("dryRun") && (spec.effect !== "write" || verb === "delete"))
    throw new Error(
      `${id}: dryRun is declared only by a write operation whose request has a body, never by delete (ATIP-0042 1)`,
    );
  if (verb === "delete" && collection !== undefined) {
    const extra = names.find(
      (name) => !["id", "parent", "commit", "planDigest", "idempotencyKey"].includes(name),
    );
    if (extra !== undefined)
      throw new Error(`${id}: delete takes no argument ${extra} (ATIP-0018 1.5)`);
  }
  if (spec.outputs.length === 0)
    throw new Error(`${spec.operation}: an operation has at least one output`);
  if (spec.examples.length === 0)
    throw new Error(`${spec.operation}: an operation has at least one example (ATIP-0022 5.1)`);
  if (spec.outputs.filter((output) => output.kind === "stream").length > 1)
    throw new Error(`${spec.operation}: at most one stream output (ATIP-0022 5.3)`);
  if (spec.outputs.some((output) => output.kind === "stream") && names.includes("idempotencyKey"))
    throw new Error(
      `${spec.operation}: this package replays no stream; a stream operation takes no idempotencyKey`,
    );
  if (spec.batch !== undefined && spec.effect === "destructive")
    throw new Error(`${spec.operation}: a destructive operation takes no batch (ATIP-0047 2.1)`);
  if (spec.planMemory !== undefined) {
    if (spec.effect !== "destructive")
      throw new Error(`${spec.operation}: planMemory is declared only by a destructive operation`);
    // no shell reads this: `~` would name a directory of that name under the working directory
    if (spec.planMemory.directory?.startsWith("~") === true)
      throw new Error(
        `${spec.operation}: planMemory.directory takes no ~: name a directory under .git/, a relative one or an absolute one`,
      );
    if (
      (spec.constraints ?? []).some(
        (constraint) =>
          constraint.rule === "requires" &&
          constraint.if.name === "commit" &&
          constraint.require.includes("planDigest"),
      )
    )
      throw new Error(
        `${spec.operation}: with planMemory commit does not require planDigest (ATIP-0041 1.3)`,
      );
  }
  const keyed = names.includes("idempotencyKey");
  if (
    !keyed &&
    [
      ...(spec.errors ?? []),
      ...(spec.validators ?? []).map((validator) => validator.error),
      ...(spec.constraints ?? []),
    ].some((declared) => declared.code === "IDEMPOTENCY_KEY_CONFLICT")
  )
    throw new Error(
      `${spec.operation}: IDEMPOTENCY_KEY_CONFLICT is declared only by an operation that takes idempotencyKey (ATIP-0022 5.2, ATIP-0043 1 step 4)`,
    );
  if (spec.reconciliation !== undefined) {
    if (!keyed)
      throw new Error(
        `${spec.operation}: reconciliation is for an operation that takes idempotencyKey (ATIP-0043 1)`,
      );
    if (
      isCoreCode(spec.reconciliation.error.code) ||
      conditionOf(spec.reconciliation.error.code) !== "REQUIRED"
    )
      throw new Error(
        `${spec.operation}: reconciliation.error ${spec.reconciliation.error.code} is a code of the tool's own whose condition is REQUIRED, such as RECONCILIATION_REQUIRED, never a core code (ATIP-0043 1 step 5)`,
      );
  } else if (keyed && spec.effect !== "read" && spec.idempotency !== "replay-safe")
    throw new Error(
      `${spec.operation}: an operation that takes idempotencyKey and is not replay-safe declares reconciliation, with a REQUIRED code for a repeat whose first outcome is unknown (ATIP-0043 1 step 5)`,
    );
  return { spec, handler };
}
