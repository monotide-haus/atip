/**
 * What the core asks while it runs a request: what the binding told of the request, the hooks and the stores of the
 * tool, and what is made of one that breaks.
 */
import { Cause, Context, Data, Effect } from "effect";
import type { HostContext, Interruptible, StoreFailure } from "../core.ts";

/**
 * What the binding told of the request that runs. The code of the operation runs under it too, but the key is no
 * export, so it never sees it.
 */
export const CurrentHost = Context.Reference<
  HostContext & { readonly interruptible: Interruptible }
>("@monotide/atip/core/services/CurrentHost", {
  defaultValue: () => ({ interruptible: Effect.interruptible }),
});

/**
 * What an `INTERNAL` answer says of a defect: no thrown text, no stack and nothing of an undeclared failure, which may
 * hold a host name, a credential or a query. These go to `RequestContext.defect` only.
 */
export const DEFECT_MESSAGE = "an unexpected defect";

/**
 * A hook of the host, which the request's caller interrupts when it leaves. A hook that interrupts itself is a defect of
 * the hook: the request goes on, and is answered.
 */
export const hooked = <A, E, R>(
  interruptible: Interruptible,
  hook: () => Effect.Effect<A, E, R>,
): Effect.Effect<A, E, R> =>
  Effect.catchCauseIf(interruptible(Effect.suspend(hook)), Cause.hasInterrupts, (cause) =>
    // where the caller left, this stops at the first
    Effect.andThen(interruptible(Effect.void), Effect.die(Cause.squash(cause))),
  );

/** A method of a store that gave no answer: what it said or threw, for the `defect` hook, and what the caller is told. */
export class StoreBroke extends Data.TaggedError("StoreBroke")<{
  readonly cause: unknown;
  readonly message: string;
}> {}

/** Asks a store; `message` is what a failure of it is answered with. */
export const asked = <A, R>(
  message: string,
  method: () => Effect.Effect<A, StoreFailure, R>,
): Effect.Effect<A, StoreBroke, R> =>
  Effect.suspend(method).pipe(
    Effect.mapError(({ cause }) => new StoreBroke({ cause, message })),
    // failure-policy: a defect of a store is reported and answered `INTERNAL` like any other, and the key is finished
    Effect.catchDefect((cause) => Effect.fail(new StoreBroke({ cause, message: DEFECT_MESSAGE }))),
  );
