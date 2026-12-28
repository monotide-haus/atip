/**
 * The idempotency keys of one process, in memory (ATIP-0043 1).
 */
import { Deferred, Effect, Exit } from "effect";
import type { HeldOutcome, IdempotencyRow, IdempotencyStore } from "../core.ts";

/** An `IdempotencyStore` in memory, for one process; keys are kept until the process ends. */
export const memoryIdempotencyStore = (): IdempotencyStore => {
  /** A row, and the outcome the requests that found it in flight wait on; later repeats read it at once. */
  interface Kept {
    readonly row: IdempotencyRow;
    readonly outcome: Deferred.Deferred<HeldOutcome>;
  }
  const kept = new Map<string, Kept>();
  const fly = (row: IdempotencyRow): void => {
    kept.set(row.scope, { row: { ...row, state: "in-flight" }, outcome: Deferred.makeUnsafe() });
  };
  /** The row of `scope` leaves `in-flight`: its waiters learn `outcome`. */
  const finish = (scope: string, outcome: HeldOutcome): void => {
    const found = kept.get(scope);
    if (found === undefined) return;
    if (outcome.state === "released") kept.delete(scope);
    else kept.set(scope, { ...found, row: { ...found.row, ...outcome } });
    Deferred.doneUnsafe(found.outcome, Exit.succeed(outcome));
  };
  // each method is one step on the one thread, so it is atomic
  return {
    reserve: (scope, fingerprint) =>
      Effect.sync(() => {
        const found = kept.get(scope);
        if (found !== undefined)
          return {
            kind: "held",
            fingerprint: found.row.fingerprint,
            outcome: Deferred.await(found.outcome),
          };
        fly({ scope, fingerprint, state: "in-flight" });
        return { kind: "reserved" };
      }),
    claim: (scope) =>
      Effect.sync(() => {
        const row = kept.get(scope)?.row;
        if (row?.state !== "unknown") return false;
        fly(row);
        return true;
      }),
    settle: (scope, answer) => Effect.sync(() => finish(scope, { state: "settled", answer })),
    release: (scope) => Effect.sync(() => finish(scope, { state: "released" })),
    markUnknown: (scope) =>
      Effect.sync(() => {
        if (kept.get(scope)?.row.state === "in-flight") finish(scope, { state: "unknown" });
      }),
  };
};
