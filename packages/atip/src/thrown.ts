/**
 * A rejection that the contract counts as a defect: typed on its way into the error channel, then died with what was
 * thrown as it was, so a `defect` hook and `observe` see that value.
 */
import { Data, Effect } from "effect";

class Rejected extends Data.TaggedError("Rejected")<{ readonly cause: unknown }> {}

/** A promise that is not expected to reject. */
export const orDefect = <A>(promise: () => PromiseLike<A>): Effect.Effect<A> =>
  Effect.tryPromise({ try: promise, catch: (cause) => new Rejected({ cause }) }).pipe(
    // failure-policy: the rejection stays a failure of the fiber: a defect that carries what was thrown
    Effect.catch(({ cause }) => Effect.die(cause)),
  );
