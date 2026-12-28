/**
 * Where a tool keeps the plans it showed (ATIP-0041 1.6): under the key of one operation, context, caller, party and
 * arguments, the `planDigest` of the last preview that party was shown, so that it may commit without sending it.
 * No limit of time or number applies: a digest that no longer fits is `PLAN_STALE`.
 */
import { Effect, HashMap, Option, Ref } from "effect";
import type { StoreFailure } from "./core.ts";

/**
 * The notes of the plans shown. A key is 64 lower-case hex digits. Each method runs inside the request that needs it,
 * with the services `R` the host provided to it; the `cause` of its `StoreFailure` goes to the `defect` hook.
 */
export interface PlanStore<R = never> {
  /** The digest noted under `key`. */
  readonly read: (key: string) => Effect.Effect<string | undefined, StoreFailure, R>;
  /** Notes `digest` under `key`, in place of an earlier one. */
  readonly write: (key: string, digest: string) => Effect.Effect<void, StoreFailure, R>;
  /** Removes the note of `key` and answers the digest it held, in one step: of two concurrent calls, one gets it. */
  readonly take: (key: string) => Effect.Effect<string | undefined, StoreFailure, R>;
}

/** A `PlanStore` in memory, for one process; the default of HTTP and MCP. */
export const memoryPlanStore = (): PlanStore => {
  const notes = Ref.makeUnsafe(HashMap.empty<string, string>());
  return {
    read: (key) =>
      Effect.map(Ref.get(notes), (held) => Option.getOrUndefined(HashMap.get(held, key))),
    write: (key, digest) => Ref.update(notes, (held) => HashMap.set(held, key, digest)),
    take: (key) =>
      Ref.modify(notes, (held) => [
        Option.getOrUndefined(HashMap.get(held, key)),
        HashMap.remove(held, key),
      ]),
  };
};
