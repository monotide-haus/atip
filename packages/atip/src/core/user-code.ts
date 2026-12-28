/**
 * The code a tool brings, run for one request: its handlers, its `context` and `resolve`, its `authorize`; and what is told of a defect in it.
 */
import { Cause, Effect, Exit, Option } from "effect";
import { type CatalogOperation, impliedCodes } from "../catalog.ts";
import { ToolFailure, UndeclaredFailure } from "../codes.ts";
import {
  type Authorization,
  type AuthorizeRequest,
  type Core,
  failureOf,
  type HostContext,
  type RequestContext,
  type Validated,
} from "../core.ts";
import type { Outcome } from "./answer.ts";
import { isJson, isJsonObject, type Json, type JsonObject } from "../json.ts";
import type { AnyOperation, ContextRequest } from "../operation.ts";

/**
 * What an `INTERNAL` answer says of a defect: no thrown text, no stack and nothing of an undeclared failure, which may
 * hold a host name, a credential or a query. These go to `RequestContext.defect` only.
 */
export const DEFECT_MESSAGE = "an unexpected defect";

/** The `RequestContext` of a request, looked up from the objects its code is called with, which never show it. */
export const hosts = new WeakMap<object, HostContext>();

/** Reports a defect to the binding that asked for them; what the binding does with it never reaches the request. */
export const reportDefect = (
  hook: ((error: unknown) => void) | undefined,
  error: unknown,
): void => {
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
export const run = async <D>(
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
export const authorizeFailure = async (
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
export const authorizes = (core: Core, id: string): boolean =>
  core.authorization !== undefined &&
  (core.authorization.discovery ||
    (id !== "schema" && id !== "skills.list" && id !== "skills.get"));

/**
 * The request's context from the operation's resolver (ATIP-0001 1.6, ATIP-0024 1.1 step 4): `undefined` without one, the failure it
 * answered, or `INTERNAL` for a defect. It runs before a key is reserved, so nothing has happened when it fails.
 */
export const resolveContext = async (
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
export const resolveArguments = async (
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
