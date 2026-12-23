/**
 * Where a tool keeps the plans it showed (ATIP-0041 1.6): under the key of one operation, context, caller, party and
 * arguments, the `planDigest` of the last preview that party was shown, so that it may commit without sending it.
 * No limit of time or number applies: a digest that no longer fits is `PLAN_STALE`.
 */

/** The notes of the plans shown. A key is 64 lower-case hex digits; what a method throws goes to the `defect` hook. */
export interface PlanStore {
  /** The digest noted under `key`. */
  read(key: string): Promise<string | undefined>;
  /** Notes `digest` under `key`, in place of an earlier one. */
  write(key: string, digest: string): Promise<void>;
  /** Removes the note of `key` and answers the digest it held, in one step: of two concurrent calls, one gets it. */
  take(key: string): Promise<string | undefined>;
}

/** A `PlanStore` in memory, for one process; the default of HTTP and MCP. */
export const memoryPlanStore = (): PlanStore => {
  const notes = new Map<string, string>();
  return {
    read: async (key) => notes.get(key),
    write: async (key, digest) => {
      notes.set(key, digest);
    },
    take: async (key) => {
      const digest = notes.get(key);
      notes.delete(key);
      return digest;
    },
  };
};
