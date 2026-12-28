/**
 * The idempotency keys of one process, in memory (ATIP-0043 1).
 */
import type { HeldOutcome, IdempotencyRow, IdempotencyStore } from "../core.ts";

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
