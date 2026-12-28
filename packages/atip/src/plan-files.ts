/** The `PlanStore` in files, one per note, for a CLI: each call is a process of its own (ATIP-0041 1.6). */
import { mkdir, readFile, rename, rm, stat, writeFile } from "node:fs/promises";
import { dirname, join, resolve } from "node:path";
import * as SecureRandom from "effect/crypto/SecureRandom";
import type { PlanStore } from "./plan-memory.ts";

/** A `directory` under `.git/`: what follows `.git` in it. */
const UNDER_GIT = /^(?:\.\/)?\.git(?:\/(.*))?$/;

/**
 * Where `directory` is. `.git/…` lies in the git directory of the repository around the working directory, which in a
 * linked worktree or a submodule is the one the file `.git` names; `undefined` where no repository is around.
 */
const placeOf = async (directory: string): Promise<string | undefined> => {
  const under = UNDER_GIT.exec(directory);
  if (under === null) return directory;
  const rest = under[1] ?? "";
  let at = process.cwd();
  for (;;) {
    const dot = join(at, ".git");
    const found = await stat(dot).catch(() => undefined);
    if (found?.isDirectory() === true) return join(dot, rest);
    if (found?.isFile() === true) {
      const named = /^gitdir: (.*\S)/m.exec(await readFile(dot, "utf8"))?.[1];
      return named === undefined ? undefined : join(resolve(at, named), rest);
    }
    const parent = dirname(at);
    if (parent === at) return undefined;
    at = parent;
  }
};

/**
 * The notes under `directory`, readable by their owner alone. A note is written beside its file and renamed over it, and
 * taken by renaming it away, so that processes that share the directory see a whole note or none. A directory that cannot
 * hold notes remembers nothing: `read` and `take` find none, so a commit with its digest still runs, and `write` throws,
 * so the commit step keeps the digest.
 */
export const filePlanStore = (directory: string): PlanStore => {
  /** The text of the note `key` at `file`, none where it cannot be read. */
  const textOf = (file: string): Promise<string | undefined> =>
    readFile(file, "utf8").catch(() => undefined);
  return {
    read: async (key) => {
      const place = await placeOf(directory);
      return place === undefined ? undefined : textOf(join(place, key));
    },
    write: async (key, digest) => {
      const place = await placeOf(directory);
      if (place === undefined) throw new Error(`no repository is around to hold ${directory}`);
      await mkdir(place, { recursive: true, mode: 0o700 });
      const written = join(place, `${key}.${SecureRandom.uuidV4Unsafe()}`);
      await writeFile(written, digest, { mode: 0o600 });
      await rename(written, join(place, key));
    },
    take: async (key) => {
      const place = await placeOf(directory);
      if (place === undefined) return undefined;
      const taken = join(place, `${key}.${SecureRandom.uuidV4Unsafe()}`);
      try {
        await rename(join(place, key), taken);
      } catch {
        return undefined;
      }
      const digest = await textOf(taken);
      await rm(taken, { force: true }).catch(() => {});
      return digest;
    },
  };
};
