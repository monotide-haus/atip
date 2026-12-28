/**
 * The code a tool brings, run for one request: its handlers, its `context` and `resolve`, its `authorize`; and what is told of a defect in it.
 */
import { Cause, Console, Effect, Exit, Fiber, Option } from "effect";
import { type CatalogOperation, operationOf } from "../catalog.ts";
import { impliedCodes } from "../catalog/declared.ts";
import { ToolFailure, UndeclaredFailure } from "../codes.ts";
import { type AuthorizeRequest, type Core, failureOf, type Validated } from "../core.ts";
import { isJson, isJsonObject, type Json, type JsonObject } from "../json.ts";
import type { AnyOperation, ContextRequest } from "../operation.ts";
import type { Outcome } from "./answer.ts";
import { Authorizer, CurrentHost } from "./services.ts";

/**
 * What an `INTERNAL` answer says of a defect: no thrown text, no stack and nothing of an undeclared failure, which may
 * hold a host name, a credential or a query. These go to `RequestContext.defect` only.
 */
export const DEFECT_MESSAGE = "an unexpected defect";

/** Reports a defect to the binding that asked for them; what the binding does with it never reaches the request. */
export const reportDefect = (error: unknown): Effect.Effect<void> =>
  Effect.flatMap(CurrentHost, ({ defect }) =>
    defect === undefined
      ? Effect.void
      : // failure-policy: a throw of the `defect` hook is dropped, as `RequestContext.defect` says
        Effect.catch(
          Effect.try(() => defect(error)),
          () => Effect.void,
        ),
  );

/** An undeclared failure is logged once: by the request's `defect` hook, or else as one line on `console.error`. */
const reportUndeclared = (failure: UndeclaredFailure): Effect.Effect<void> =>
  Effect.flatMap(CurrentHost, ({ defect }) =>
    defect === undefined
      ? Console.error(failure.message)
      : // failure-policy: where the hook did not take it, the line does
        Effect.catch(
          Effect.try(() => defect(failure)),
          () => Console.error(failure.message),
        ),
  );

/**
 * Whether the code of operation `id` may answer `code`: what its CLI catalog lists in `errors`, or what its features imply
 * (ATIP-0022 5.2). The CLI catalog on every binding: the others drop `input.batch`, and with it `BATCH_INCOMPLETE`.
 * `INTERNAL` is implied, but returned by the code it is judged as undeclared: its text is usually that of a caught error.
 */
const declared = (core: Core, id: string, code: string): boolean => {
  if (code === "INTERNAL") return false;
  const { document, arguments: args } = operationOf(core.catalog, id);
  return (
    document.errors?.includes(code) === true ||
    impliedCodes(document, args).some((implied) => implied === code)
  );
};

/**
 * Runs a piece of the operation's code, called for the request `from`; a throw while it builds its effect is a defect like
 * one while the effect runs. A failure of a code the operation may not answer becomes the same `INTERNAL` as a throw.
 *
 * The code has a fiber of its own: what it forks ends with it, and one that interrupts itself, or is interrupted by what
 * it started, ends this run alone. The request waits for that end either way, and so for what its key is left as.
 */
export const run = Effect.fnUntraced(function* <D>(
  core: Core,
  from: ContextRequest,
  code: () => Effect.Effect<D, unknown>,
): Effect.fn.Return<Outcome<D>> {
  const fiber = yield* Effect.forkChild(Effect.suspend(code), { startImmediately: true });
  const exit = yield* Fiber.await(fiber);
  if (Exit.isSuccess(exit)) return { kind: "data", value: exit.value };
  const error = Cause.findErrorOption(exit.cause);
  if (Option.isSome(error) && error.value instanceof ToolFailure) {
    const failure: ToolFailure = error.value;
    if (declared(core, from.operation, failure.code))
      return { kind: "failure", failure, defect: false };
    const { requestId } = yield* CurrentHost;
    yield* reportUndeclared(new UndeclaredFailure(from.operation, failure, requestId));
  } else yield* reportDefect(Cause.squash(exit.cause));
  return {
    kind: "failure",
    failure: failureOf("INTERNAL", { message: DEFECT_MESSAGE }),
    defect: true,
  };
});

/** A deep copy of the arrays and plain objects of `value`, frozen: what `authorize` is given, so that writing to it changes nothing the handler sees. */
const copyOf = (value: unknown): unknown => {
  if (Array.isArray(value)) return Object.freeze(value.map(copyOf));
  if (
    value !== null &&
    typeof value === "object" &&
    (Object.getPrototypeOf(value) === Object.prototype || Object.getPrototypeOf(value) === null)
  )
    return Object.freeze(
      Object.fromEntries(Object.entries(value).map(([key, member]) => [key, copyOf(member)])),
    );
  return value;
};

const frozenCopy = <T>(value: T): T =>
  // unchecked-cast: a deep copy has the members of what it copies, which no signature of `copyOf` can say
  copyOf(value) as T;

/** What an answer of `authorize` makes of the request: `undefined` proceeds, a failure of a code in the registry refuses. */
const judged = (core: Core, answer: unknown): ToolFailure | undefined => {
  if (answer === undefined) return undefined;
  if (!(answer instanceof ToolFailure))
    return failureOf("INTERNAL", { message: "authorize answered neither undefined nor a failure" });
  if (!core.registry.has(answer.code))
    return failureOf("INTERNAL", {
      message: `authorize answered ${answer.code}, which is in no registry`,
    });
  return answer;
};

/** The builtins `authorize` is asked about only when the tool asks for them. */
const DISCOVERY: ReadonlyArray<string> = ["schema", "skills.list", "skills.get"];

/**
 * The failure that stops a request before any code of its operation runs, or `undefined` when `authorize` let it proceed
 * or is not asked. Only an answer of `undefined` proceeds: a failure of a code in the registry refuses with that code; a
 * throw, a timeout, a failure of a code in no registry and any other answer refuse with `INTERNAL`.
 */
export const authorizeFailure = Effect.fnUntraced(function* (
  core: Core,
  request: AuthorizeRequest,
): Effect.fn.Return<ToolFailure | undefined> {
  const authorizer = Option.getOrUndefined(yield* Effect.serviceOption(Authorizer));
  if (authorizer === undefined || (!authorizer.discovery && DISCOVERY.includes(request.operation)))
    return undefined;
  return yield* authorizer.check(frozenCopy(request)).pipe(
    Effect.map((answer) => judged(core, answer)),
    Effect.catchTags({
      AuthorizeThrew: ({ cause }) =>
        Effect.as(reportDefect(cause), failureOf("INTERNAL", { message: DEFECT_MESSAGE })),
      AuthorizeTimeout: (error) =>
        Effect.as(reportDefect(error), failureOf("INTERNAL", { message: error.message })),
    }),
  );
});

/**
 * The request's context from the operation's resolver (ATIP-0001 1.6, ATIP-0024 1.1 step 4): `undefined` without one, the failure it
 * answered, or `INTERNAL` for a defect. It runs before a key is reserved, so nothing has happened when it fails.
 */
export const resolveContext = Effect.fnUntraced(function* (
  core: Core,
  definition: AnyOperation,
  validated: Validated,
  request: ContextRequest,
): Effect.fn.Return<JsonObject | ToolFailure | undefined> {
  const resolver = definition.spec.context;
  if (resolver === undefined) return undefined;
  const outcome = yield* run(core, request, () =>
    resolver({ call: request, input: validated.values }),
  );
  if (outcome.kind === "failure") return outcome.failure;
  if (!isJsonObject(outcome.value))
    return failureOf("INTERNAL", {
      message: `${definition.spec.operation}: its context resolver answered no object`,
    });
  return outcome.value;
});

/**
 * The arguments as the steps of ATIP-0024 1.1 step 4 see them (ATIP-0056 3.2): where the operation has a `resolve` and it
 * gave an identifier's digits their whole value, a copy with it. It runs before `authorize` and the context resolver, so
 * that neither decides on digits; `resolve` looks only among what the caller of `request` may see.
 */
export const resolveArguments = Effect.fnUntraced(function* (
  core: Core,
  operation: CatalogOperation,
  validated: Validated,
  request: ContextRequest,
): Effect.fn.Return<Validated | ToolFailure> {
  const resolve = operation.definition?.spec.resolve;
  if (resolve === undefined) return validated;
  const outcome = yield* run(core, request, () =>
    resolve({ call: request, input: validated.values }),
  );
  if (outcome.kind === "failure") return outcome.failure;
  const { values } = validated;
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
});
