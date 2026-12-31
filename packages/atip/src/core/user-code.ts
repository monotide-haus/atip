/**
 * The code a tool brings, run for one request: its handlers, its `context` and `resolve`, its `authorize`; and what is told of a defect in it.
 */
import { Cause, Console, Data, Effect, Exit, Fiber, Option } from "effect";
import { type CatalogOperation, operationOf } from "../catalog.ts";
import { impliedCodes } from "../catalog/declared.ts";
import { ToolFailure, UndeclaredFailure } from "../codes.ts";
import { type AuthorizeRequest, type Core, failureOf, type Validated } from "../core.ts";
import { isJson, isJsonObject, type Json, type JsonObject } from "../json.ts";
import type { AnyOperation, ContextRequest } from "../operation.ts";
import type { Outcome } from "./answer.ts";
import { type ActiveHost, DEFECT_MESSAGE, hooked } from "./services.ts";

/** Reports a defect to the binding that asked for them; what the binding does with it never reaches the request. */
export const reportDefect = <RHost>(
  host: ActiveHost<RHost>,
  error: unknown,
): Effect.Effect<void, never, RHost> => {
  const { defect } = host;
  return defect === undefined
    ? Effect.void
    : // failure-policy: a defect of the `defect` hook is dropped, as `RequestContext.defect` says
      Effect.catchDefect(
        Effect.suspend(() => defect(error)),
        () => Effect.void,
      );
};

/** An undeclared failure is logged once: by the request's `defect` hook, or else as one line on `console.error`. */
const reportUndeclared = <RHost>(
  host: ActiveHost<RHost>,
  failure: UndeclaredFailure,
): Effect.Effect<void, never, RHost> => {
  const { defect } = host;
  return defect === undefined
    ? Console.error(failure.message)
    : // failure-policy: where the hook did not take it, the line does
      Effect.catchDefect(
        Effect.suspend(() => defect(failure)),
        () => Console.error(failure.message),
      );
};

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
 * it started, ends this run alone. The request waits for that end either way, and so for what its key is left as. A
 * caller that leaves interrupts the code, but not code that makes an effect (`toItsEnd`), whose outcome nobody could
 * then tell.
 */
export const run = Effect.fnUntraced(function* <D, R, RHost>(
  core: Core<R>,
  host: ActiveHost<RHost>,
  from: ContextRequest,
  code: () => Effect.Effect<D, unknown, R>,
  toItsEnd = false,
): Effect.fn.Return<Outcome<D>, never, R | RHost> {
  const { interruptible, requestId } = host;
  const fiber = yield* Effect.forkChild(Effect.suspend(code), { startImmediately: true });
  const ended = Fiber.await(fiber);
  const exit = yield* toItsEnd
    ? ended
    : Effect.onInterrupt(interruptible(ended), () => Fiber.interrupt(fiber));
  if (Exit.isSuccess(exit)) return { kind: "data", value: exit.value };
  const error = Cause.findErrorOption(exit.cause);
  if (Option.isSome(error) && error.value instanceof ToolFailure) {
    const failure: ToolFailure = error.value;
    if (declared(core, from.operation, failure.code))
      return { kind: "failure", failure, defect: false };
    yield* reportUndeclared(host, new UndeclaredFailure(from.operation, failure, requestId));
  } else yield* reportDefect(host, Cause.squash(exit.cause));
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

const frozenJson = (value: Json): Json => {
  if (Array.isArray(value)) return Object.freeze(value.map(frozenJson));
  if (isJsonObject(value)) return frozenJsonObject(value);
  return value;
};

const frozenJsonObject = (object: JsonObject): JsonObject =>
  Object.freeze(
    Object.fromEntries(Object.entries(object).map(([key, member]) => [key, frozenJson(member)])),
  );

const frozenRecord = (
  record: Readonly<Record<string, unknown>>,
): Readonly<Record<string, unknown>> =>
  Object.freeze(
    Object.fromEntries(Object.entries(record).map(([key, member]) => [key, copyOf(member)])),
  );

const frozenRequest = (request: AuthorizeRequest): AuthorizeRequest =>
  Object.freeze({
    operation: request.operation,
    binding: request.binding,
    ...(request.caller === undefined ? {} : { caller: request.caller }),
    request: frozenJsonObject(request.request),
    arguments: frozenRecord(request.arguments),
  });

/** `authorize` gave no answer in the time it has. */
class AuthorizeTimeout extends Data.TaggedError("AuthorizeTimeout")<{ readonly timeout: number }> {
  override get message(): string {
    return `authorize gave no answer within ${this.timeout} ms`;
  }
}

/** The failure of a request whose `authorize` broke: the `defect` hook is told why, the caller only `message`. */
const unauthorized = <RHost>(host: ActiveHost<RHost>, error: unknown, message: string) =>
  Effect.as(reportDefect(host, error), failureOf("INTERNAL", { message }));

/** The builtins `authorize` is asked about only when the tool asks for them. */
const DISCOVERY: ReadonlyArray<string> = ["schema", "skills.list", "skills.get"];

/**
 * The failure that stops a request before any code of its operation runs, or `undefined` when `authorize` let it proceed
 * or is not asked. Only a success without a value proceeds: a failure of a code in the registry refuses with that code; a
 * defect, a timeout, a failure of a code in no registry and any other answer refuse with `INTERNAL`.
 */
export const authorizeFailure = Effect.fnUntraced(function* <R, RHost>(
  core: Core<R>,
  host: ActiveHost<RHost>,
  request: AuthorizeRequest,
): Effect.fn.Return<ToolFailure | undefined, never, R | RHost> {
  const { authorization } = core;
  if (
    authorization === undefined ||
    (!authorization.discovery && DISCOVERY.includes(request.operation))
  )
    return undefined;
  const { check, timeout } = authorization;
  const { interruptible } = host;
  const asking = () => check(frozenRequest(request));
  const answer: Effect.Effect<unknown, unknown, R> = hooked(
    interruptible,
    timeout === undefined
      ? asking
      : () =>
          Effect.timeoutOrElse(Effect.suspend(asking), {
            duration: timeout,
            orElse: () => Effect.fail(new AuthorizeTimeout({ timeout })),
          }),
  );
  return yield* answer.pipe(
    Effect.map((value) =>
      // what a hook written without types answers: a refusal it returned must not let the request proceed
      value === undefined
        ? undefined
        : failureOf("INTERNAL", { message: "authorize answered neither undefined nor a failure" }),
    ),
    // failure-policy: what `authorize` fails with is the refusal itself, answered as the tool's failure
    Effect.catch((error) => {
      if (error instanceof AuthorizeTimeout) return unauthorized(host, error, error.message);
      if (!(error instanceof ToolFailure)) return unauthorized(host, error, DEFECT_MESSAGE);
      const failure: ToolFailure = error;
      return Effect.succeed(
        core.registry.has(failure.code)
          ? failure
          : failureOf("INTERNAL", {
              message: `authorize answered ${failure.code}, which is in no registry`,
            }),
      );
    }),
    // failure-policy: a defect of `authorize` goes to the `defect` hook, and refuses the request with `INTERNAL`
    Effect.catchDefect((defect) => unauthorized(host, defect, DEFECT_MESSAGE)),
  );
});

/**
 * The request's context from the operation's resolver (ATIP-0001 1.6, ATIP-0024 1.1 step 4): `undefined` without one, the failure it
 * answered, or `INTERNAL` for a defect. It runs before a key is reserved, so nothing has happened when it fails.
 */
export const resolveContext = Effect.fnUntraced(function* <R, RHost>(
  core: Core<R>,
  host: ActiveHost<RHost>,
  definition: AnyOperation<R>,
  validated: Validated,
  request: ContextRequest,
): Effect.fn.Return<JsonObject | ToolFailure | undefined, never, R | RHost> {
  const resolver = definition.spec.context;
  if (resolver === undefined) return undefined;
  const outcome = yield* run(core, host, request, () =>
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
export const resolveArguments = Effect.fnUntraced(function* <R, RHost>(
  core: Core<R>,
  host: ActiveHost<RHost>,
  operation: CatalogOperation<R>,
  validated: Validated,
  request: ContextRequest,
): Effect.fn.Return<Validated | ToolFailure, never, R | RHost> {
  const resolve = operation.definition?.spec.resolve;
  if (resolve === undefined) return validated;
  const outcome = yield* run(core, host, request, () =>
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
