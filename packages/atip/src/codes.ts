/**
 * Error codes, conditions and registries (ATIP-0002, ATIP-0003). A code a tool defines is `<SUBJECT>_<CONDITION>`; the condition fixes
 * `refused` and the default `retryable`, so `defineError` derives both from the code and a call site never sets them.
 * The twelve core codes come with the package's wording, which a tool replaces by defining the same code itself.
 * `defineWarning` gives a warning registry row and its constructor.
 */
import { Data, Effect } from "effect";
import type { Json, JsonObject } from "./json.ts";

/** The sixteen conditions with their `refused` and default `retryable` (ATIP-0002 2.2). */
export const CONDITIONS = {
  INVALID: { refused: true, retryable: false },
  REQUIRED: { refused: true, retryable: false },
  NOT_FOUND: { refused: true, retryable: false },
  EXISTS: { refused: true, retryable: false },
  CONFLICT: { refused: true, retryable: false },
  STALE: { refused: true, retryable: false },
  EXPIRED: { refused: true, retryable: false },
  DENIED: { refused: true, retryable: false },
  UNSUPPORTED: { refused: true, retryable: false },
  TOO_LARGE: { refused: true, retryable: false },
  LIMITED: { refused: true, retryable: true },
  CORRUPT: { refused: true, retryable: false },
  UNAVAILABLE: { refused: true, retryable: true },
  FAILED: { refused: false, retryable: false },
  INCOMPLETE: { refused: false, retryable: false },
  TIMEOUT: { refused: false, retryable: true },
} as const;

/** A condition word (ATIP-0002 2.1). */
export type Condition = keyof typeof CONDITIONS;

const isCondition = (word: string): word is Condition => Object.hasOwn(CONDITIONS, word);

const CODE_GRAMMAR =
  /^[A-Z][A-Z0-9]*(?:_[A-Z0-9]+)*_(INVALID|REQUIRED|NOT_FOUND|EXISTS|CONFLICT|STALE|EXPIRED|DENIED|UNSUPPORTED|TOO_LARGE|LIMITED|CORRUPT|UNAVAILABLE|FAILED|INCOMPLETE|TIMEOUT)$/;

/** The twelve core codes (ATIP-0002 4.1) and their conditions; `INTERNAL` and `UNVERIFIABLE` have none. */
export const CORE_CODES = {
  INPUT_INVALID: "INVALID",
  INPUT_CONFLICT: "CONFLICT",
  INPUT_TOO_LARGE: "TOO_LARGE",
  OPERATION_NOT_FOUND: "NOT_FOUND",
  OPERATION_REQUIRED: "REQUIRED",
  AUTHENTICATION_REQUIRED: "REQUIRED",
  PLAN_STALE: "STALE",
  CURSOR_INVALID: "INVALID",
  IDEMPOTENCY_KEY_CONFLICT: "CONFLICT",
  BATCH_INCOMPLETE: "INCOMPLETE",
  INTERNAL: undefined,
  UNVERIFIABLE: undefined,
} as const satisfies Record<string, Condition | undefined>;

export type CoreCode = keyof typeof CORE_CODES;

export const isCoreCode = (code: string): code is CoreCode => Object.hasOwn(CORE_CODES, code);

/** The condition of a code: a core code's, or the one its name ends in; `undefined` outside the grammar. */
export const conditionOf = (code: string): Condition | undefined => {
  if (isCoreCode(code)) return CORE_CODES[code];
  const word = CODE_GRAMMAR.exec(code)?.[1];
  return word !== undefined && isCondition(word) ? word : undefined;
};

/** Whether a code refuses (ATIP-0002 1.2): its condition's `refused`; `INTERNAL` and `UNVERIFIABLE` ran. */
export const refusesOf = (code: string): boolean => {
  const condition = conditionOf(code);
  return condition === undefined ? false : CONDITIONS[condition].refused;
};

// ---------------------------------------------------------------------------------------------------- failures

/** A runnable step `{operation, arguments}` (ATIP-0021 1.1). */
export type Step = {
  readonly operation: string;
  readonly arguments: JsonObject;
  readonly reason?: string;
};

/** `error.hint` (ATIP-0021 2.1): prose, or a recovery step that may leave `missing` arguments to the caller. */
export type Hint =
  | { readonly text: string }
  | {
      readonly operation: string;
      readonly arguments?: JsonObject;
      readonly missing?: ReadonlyArray<string>;
      readonly text?: string;
    };

/** A warning of `meta.warnings` (ATIP-0003 1). */
export type Warning = {
  readonly code: string;
  readonly message: string;
  readonly field?: string;
};

/** Tool extension members of an error object (ATIP-0004 3.1): names of `^x-[a-z][a-z0-9-]*$`, such as `x-acme-blocked-by`. */
export type ErrorExtensions = Readonly<Record<`x-${string}`, Json>>;

const EXTENSION_MEMBER = /^x-[a-z][a-z0-9-]*$/u;

/** One item of `error.details` (ATIP-0002 1.1). */
export interface ErrorDetail {
  readonly code: string;
  readonly message: string;
  readonly reason?: string;
  readonly field?: string;
  readonly hint?: Hint;
  readonly expected?: ReadonlyArray<string>;
  readonly received?: Json;
  readonly suggestions?: ReadonlyArray<string>;
  readonly extensions?: ErrorExtensions;
}

/** The state of accepted work (ATIP-0044 1.2); a caller reads an unknown state as `working`. */
export type WorkState = "working" | "done" | "failed" | "cancelled";

/** What a failure says besides its code: the error object's members and what goes with it in the envelope. */
export interface FailureDetails<Reason extends string = string> {
  readonly message: string;
  /** One of the code's registered reasons (ATIP-0002 6). */
  readonly reason?: Reason;
  /** RFC 6901 pointer into the input document (ATIP-0002 1.1). */
  readonly field?: string;
  readonly hint?: Hint;
  readonly expected?: ReadonlyArray<string>;
  /** The rejected value of a tool's own refusal, one it knows holds no secret: the package sets none for what it refuses (ATIP-0006 1.1). */
  readonly received?: Json;
  readonly suggestions?: ReadonlyArray<string>;
  /** Every problem of one input when it has several, the failure's own first (ATIP-0002 1.1). */
  readonly details?: ReadonlyArray<ErrorDetail>;
  /** `x-` members of the error object itself: what a caller of this tool reads besides the contract's members (ATIP-0004 3.1). */
  readonly extensions?: ErrorExtensions;
  /** The partial report of an operation that ran (`refused: false` only, ATIP-0002 1.3). */
  readonly data?: unknown;
  readonly next?: ReadonlyArray<Step>;
  readonly warnings?: ReadonlyArray<Warning>;
  /** On a monitor's failure: the work, the state it reached and its times (ATIP-0044 1.2). */
  readonly work?: {
    readonly id: string;
    readonly state: WorkState;
    readonly createdAt: string;
    readonly updatedAt: string;
  };
  /**
   * Seconds after which the caller may repeat (ATIP-0002 1.1 `error.retryAfter`): only on a code whose registered
   * `retryable` is `true` (a `LIMITED` or `UNAVAILABLE` refusal, a `TIMEOUT`); mirrored in HTTP `Retry-After`.
   */
  readonly retryAfter?: number;
}

/**
 * A failure of a registered code: what a handler fails with. `refused` and `retryable` come from the code's registry
 * row, never from the call site (ATIP-0002 5.2).
 */
export class ToolFailure<
  Code extends string = string,
  Reason extends string = string,
> extends Data.TaggedError("ToolFailure")<{
  readonly code: Code;
  readonly details: FailureDetails<Reason>;
}> {
  override get message(): string {
    return this.details.message;
  }
}

/**
 * What the defect hooks (`RequestContext.defect`, `observe` of `fetchHandler`) receive when an operation's code fails with
 * a code the operation neither lists in `errors` nor implies (ATIP-0022 5.2), or returns `INTERNAL`: the answer is
 * `INTERNAL` and holds nothing of the failure. `message` is one line that is safe to log. `cause` is the failure as the
 * code returned it: written as it is to a log or a trace, it can carry a person's text or a secret, so log `operation`,
 * `code` and `requestId`.
 */
export class UndeclaredFailure extends Error {
  /** The operation id. */
  readonly operation: string;
  /** The undeclared code, or `(malformed code)` for a value that is no code of ATIP-0002 2.1. */
  readonly code: string;
  /** The request's `x-request-id`, when `requestMeta` of `fetchHandler` gave one. */
  declare readonly requestId?: string;

  constructor(operation: string, failure: ToolFailure, requestId?: string) {
    // a cast can put any value here, such as an upstream's text, which would forge a log line or carry a secret into it
    const raw: unknown = failure.code;
    const code =
      typeof raw === "string" &&
      (isCoreCode(raw) || (raw.length <= 63 && conditionOf(raw) !== undefined))
        ? raw
        : "(malformed code)";
    const what =
      code === "INTERNAL"
        ? "returned INTERNAL"
        : `failed with ${code}, which the operation does not declare`;
    super(`${operation} ${what}${requestId === undefined ? "" : ` (request ${requestId})`}`, {
      cause: failure,
    });
    this.name = "UndeclaredFailure";
    this.operation = operation;
    this.code = code;
    if (requestId !== undefined) this.requestId = requestId;
  }
}

// ---------------------------------------------------------------------------------------------------- registries

/** One reason of a registry row (ATIP-0002 6). */
export type ReasonEntry = {
  readonly reason: string;
  readonly meaning: string;
  readonly fix: string;
};

/** One error registry row (ATIP-0002 5, `registry-entry.schema.json`). */
export type RegistryEntry = {
  readonly code: string;
  readonly refused: boolean;
  readonly retryable: boolean;
  /** Only on a `FAILED` code: the operation ran to completion and reports a negative verdict (ATIP-0002 5.1). */
  readonly verdict?: true;
  readonly meaning: string;
  readonly fix: string;
  readonly reasons?: ReadonlyArray<ReasonEntry>;
};

/** One warning registry row (ATIP-0003 1, `warning-entry.schema.json`). */
export type WarningEntry = {
  readonly code: string;
  readonly meaning: string;
  readonly fix: string;
};

/** The texts of a reason. */
export interface ReasonText {
  readonly meaning: string;
  readonly fix: string;
}

/** One registered error code as a value: its registry row and its failure constructor. */
export interface DefinedError<Code extends string = string, Reason extends string = string> {
  readonly code: Code;
  readonly entry: RegistryEntry;
  make(details: FailureDetails<Reason>): ToolFailure<Code, Reason>;
  fail(details: FailureDetails<Reason>): Effect.Effect<never, ToolFailure<Code, Reason>>;
}

/** Any defined error, for lists of them. */
export type AnyDefinedError = DefinedError<string, string>;

/** What a handler may fail with for a list of defined errors. */
export type FailureOf<E> =
  E extends DefinedError<infer Code, infer Reason> ? ToolFailure<Code, Reason> : never;

export interface ErrorDefinition<Code extends string, Reason extends string> {
  readonly code: Code;
  readonly meaning: string;
  readonly fix: string;
  /** The code's reasons by name, in registry order (ATIP-0002 6). */
  readonly reasons?: { readonly [R in Reason]: ReasonText };
  /** Only for a `FAILED`, `INCOMPLETE` or `TIMEOUT` code: whether repeating the same request is safe (ATIP-0002 2.3). */
  readonly retryable?: boolean;
  /** Only for a `FAILED` code: a negative verdict of an operation that ran to completion, not a failure of it (ATIP-0002 5.1). */
  readonly verdict?: true;
}

/**
 * One error code of the tool (ATIP-0002 5): `<SUBJECT>_<CONDITION>`, or a core code to give it the tool's own wording.
 * Throws on a code outside the grammar, and on `retryable` given for a condition that fixes it.
 */
export const defineError = <const Code extends string, const Reason extends string = never>(
  definition: ErrorDefinition<Code, Reason>,
): DefinedError<Code, Reason> => {
  const { code } = definition;
  const condition = conditionOf(code);
  if (condition === undefined && !isCoreCode(code))
    throw new Error(`${code} is neither a core code nor <SUBJECT>_<CONDITION> (ATIP-0002 2.1)`);
  const flexible = condition === "FAILED" || condition === "INCOMPLETE" || condition === "TIMEOUT";
  if (definition.retryable !== undefined && (!flexible || isCoreCode(code)))
    throw new Error(
      `${code}: its condition fixes retryable; only a FAILED, INCOMPLETE or TIMEOUT code sets it (ATIP-0002 2.3)`,
    );
  if (definition.verdict === true && (condition !== "FAILED" || isCoreCode(code)))
    throw new Error(`${code}: verdict is declared only by a FAILED code (ATIP-0002 5.1)`);
  const refused = refusesOf(code);
  const retryable =
    definition.retryable ?? (condition === undefined ? false : CONDITIONS[condition].retryable);
  const reasons = Object.entries<ReasonText>(
    definition.reasons ?? ({} as Record<string, ReasonText>),
  ).map(([reason, text]) => ({ reason, meaning: text.meaning, fix: text.fix }));
  const entry: RegistryEntry = {
    code,
    refused,
    retryable,
    ...(definition.verdict === true ? { verdict: true as const } : {}),
    meaning: definition.meaning,
    fix: definition.fix,
    ...(reasons.length > 0 ? { reasons } : {}),
  };
  const make = (details: FailureDetails<Reason>) => {
    for (const { extensions } of [details, ...(details.details ?? [])])
      for (const name of Object.keys(extensions ?? {}))
        if (!EXTENSION_MEMBER.test(name))
          throw new Error(
            `${code}: ${name} is no extension member of an error (${EXTENSION_MEMBER.source}, ATIP-0004 3.1)`,
          );
    return new ToolFailure<Code, Reason>({ code, details });
  };
  return { code, entry, make, fail: (details) => Effect.fail(make(details)) };
};

/** One warning code (ATIP-0003 1) and its constructor. */
export interface DefinedWarning<Code extends string = string> {
  readonly code: Code;
  readonly entry: WarningEntry;
  warn(message: string, field?: string): Warning;
}

export const defineWarning = <const Code extends string>(entry: {
  readonly code: Code;
  readonly meaning: string;
  readonly fix: string;
}): DefinedWarning<Code> => ({
  code: entry.code,
  entry: { code: entry.code, meaning: entry.meaning, fix: entry.fix },
  warn: (message, field) => ({
    code: entry.code,
    message,
    ...(field === undefined ? {} : { field }),
  }),
});

/** `UNVERIFIABLE` (ATIP-0002 3.3): a check that ran and could examine nothing. An operation that can answer it lists it. */
export const Unverifiable = defineError({
  code: "UNVERIFIABLE",
  meaning: "A check ran but could examine nothing in its scope",
  fix: "Check that the scope holds something to examine (meta.coverage)",
});

/**
 * The core codes with the package's wording (ATIP-0002 4). A tool replaces a row by defining the code itself in
 * `defineTool({ errors })`; `INTERNAL`'s meaning names the tool.
 */
export const coreErrors = (tool: string) => ({
  INPUT_INVALID: defineError({
    code: "INPUT_INVALID",
    meaning:
      "The request cannot be decoded, or the input document breaks a type, requirement, constraint, domain or query rule",
    fix: "Fix the member `field` points at",
    reasons: {
      SYNTAX: {
        meaning: "The request frame is wrong: argv, method, media type, query string or header",
        fix: "Send the request in the form the binding defines",
      },
      NOT_JSON: { meaning: "The body or --input value is not JSON", fix: "Send one JSON object" },
      NOT_OBJECT: {
        meaning: "The body or --input value is JSON but not an object",
        fix: "Send one JSON object",
      },
      BODY_TIMEOUT: {
        meaning: "The request body was not complete within the time the server bounds",
        fix: "Send the whole body sooner",
      },
      UNKNOWN_ARGUMENT: {
        meaning: "The document has a member that is no argument of the operation",
        fix: "Use the arguments the schema operation lists",
      },
      MISSING_ARGUMENT: {
        meaning: "A required argument is missing",
        fix: "Give the argument `field` names",
      },
      INVALID_VALUE: {
        meaning: "A value has the wrong type or is outside its set",
        fix: "Fix the value `field` points at",
      },
      UNKNOWN_FIELD: {
        meaning: "A key of where is no queryable field of the collection",
        fix: "Use one of the fields in `expected`",
      },
      OPERATOR_NOT_ALLOWED: {
        meaning: "An operator of where is not allowed on that field",
        fix: "Use one of the operators in `expected`",
      },
      SORT_NOT_ALLOWED: {
        meaning: "An entry of sort names a field that is not sortable",
        fix: "Sort by one of the fields in `expected`",
      },
      RELATION_NOT_ALLOWED: {
        meaning: "A key of include is no relation of the collection",
        fix: "Include one of the relations in `expected`",
      },
      CONSTRAINT: {
        meaning: "The arguments break a constraint between them",
        fix: "Change the arguments the message names",
      },
      CONTROL_IN_DOCUMENT: {
        meaning: "A control argument is a key of a CLI --input document",
        fix: "Give it as a flag",
      },
      UNREADABLE: { meaning: "The file --input names cannot be read", fix: "Check the path" },
      WRONG_TOOL: {
        meaning: "The operation was called through the MCP tool of another effect",
        fix: "Call it through the tool of its effect: the hint is the same step",
      },
    },
  }),
  INPUT_CONFLICT: defineError({
    code: "INPUT_CONFLICT",
    meaning: "One request gives an argument twice with different values",
    fix: "Give the argument once",
  }),
  INPUT_TOO_LARGE: defineError({
    code: "INPUT_TOO_LARGE",
    meaning:
      "The request is over input.maxBytes or input.maxItems, or the query is over query.limits",
    fix: "Send a smaller document or a simpler query",
    reasons: {
      TOO_MANY_BYTES: {
        meaning: "The body or --input value is over input.maxBytes",
        fix: "Send a smaller document",
      },
      TOO_MANY_ITEMS: { meaning: "The batch is over input.maxItems", fix: "Send fewer items" },
      TOO_COMPLEX: {
        meaning: "The where is over the conditions, depth or listItems of query.limits",
        fix: "Narrow the filter",
      },
    },
  }),
  OPERATION_NOT_FOUND: defineError({
    code: "OPERATION_NOT_FOUND",
    meaning: "The operation id or collection is not in the catalog",
    fix: "Pick one of `expected`",
  }),
  OPERATION_REQUIRED: defineError({
    code: "OPERATION_REQUIRED",
    meaning: "A collection or nothing was named instead of an operation",
    fix: "Pick one of `expected`",
  }),
  AUTHENTICATION_REQUIRED: defineError({
    code: "AUTHENTICATION_REQUIRED",
    meaning: "The request has no valid credential",
    fix: "Obtain a credential and repeat the request",
    reasons: {
      MISSING: {
        meaning: "The request carries no credential",
        fix: "Send the credential the deployment issued",
      },
      INVALID: {
        meaning: "The credential is not one this tool issued",
        fix: "Obtain a new credential",
      },
      EXPIRED: { meaning: "The credential lapsed", fix: "Obtain a new credential" },
      REPLAYED: {
        meaning: "The credential was already used",
        fix: "Obtain a new credential and do not resend a used one",
      },
    },
  }),
  PLAN_STALE: defineError({
    code: "PLAN_STALE",
    meaning: "The recomputed plan has another digest than the one committed",
    fix: "Preview again for a new digest",
  }),
  CURSOR_INVALID: defineError({
    code: "CURSOR_INVALID",
    meaning: "The cursor was not printed by this operation with these arguments",
    fix: "Start again without cursor",
    reasons: {
      FOREIGN: {
        meaning: "The cursor was not printed by this operation",
        fix: "Start again without cursor",
      },
      ARGUMENTS_CHANGED: {
        meaning: "The cursor was printed for other filter arguments",
        fix: "Repeat the first page's arguments with the cursor, or start again without it",
      },
    },
  }),
  IDEMPOTENCY_KEY_CONFLICT: defineError({
    code: "IDEMPOTENCY_KEY_CONFLICT",
    meaning: "The idempotency key was used before with other arguments",
    fix: "Use a new key, or repeat the first request's arguments",
  }),
  BATCH_INCOMPLETE: defineError({
    code: "BATCH_INCOMPLETE",
    meaning: "A batch stopped during execution; data.items says which items ran",
    fix: "Fix the failed item and send it and the skipped items again",
  }),
  INTERNAL: defineError({
    code: "INTERNAL",
    meaning: `A bug in ${tool}`,
    fix: "Report it with the request and the message",
  }),
  UNVERIFIABLE: Unverifiable,
});

/** `SKILL_NOT_FOUND`, the refusal of `skills.get` for an unknown guide (ATIP-0046 1.1), with the package's wording. */
export const SkillNotFound = defineError({
  code: "SKILL_NOT_FOUND",
  meaning: "No guide has this id",
  fix: "Pick one of `expected`",
});

/**
 * The core codes as values for a handler that answers one (a `CURSOR_INVALID` its cursor check finds, an `UNVERIFIABLE`
 * check). The types let every handler fail with any of them; an operation answers one only when it lists it in `errors`
 * or implies it (ATIP-0022 5.2). The registry rows come from `defineTool`.
 */
export const CoreErrors = coreErrors("the tool");

/** The failure of a core code, which every handler's error channel admits. */
export type CoreFailure = ToolFailure<CoreCode, string>;
