/** The `PlanStore` in files, one per note, for a CLI: each call is a process of its own (ATIP-0041 1.6). */
import { mkdir, readFile, rename, rm, writeFile } from "node:fs/promises";
import { join } from "node:path";
import type { PlanStore } from "./plan-memory.ts";

/** The text of `file`, or `undefined` when there is none. */
const textOf = async (file: string): Promise<string | undefined> => {
  try {
    return await readFile(file, "utf8");
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code === "ENOENT") return undefined;
    throw error;
  }
};

/**
 * The notes under `directory`, readable by their owner alone. A note is written beside its file and renamed over it, and
 * taken by renaming it away, so that processes that share the directory see a whole note or none.
 */
export const filePlanStore = (directory: string): PlanStore => ({
  read: (key) => textOf(join(directory, key)),
  write: async (key, digest) => {
    await mkdir(directory, { recursive: true, mode: 0o700 });
    const written = join(directory, `${key}.${crypto.randomUUID()}`);
    await writeFile(written, digest, { mode: 0o600 });
    await rename(written, join(directory, key));
  },
  take: async (key) => {
    const taken = join(directory, `${key}.${crypto.randomUUID()}`);
    try {
      await rename(join(directory, key), taken);
    } catch (error) {
      if ((error as NodeJS.ErrnoException).code === "ENOENT") return undefined;
      throw error;
    }
    const digest = await textOf(taken);
    await rm(taken, { force: true });
    return digest;
  },
});
