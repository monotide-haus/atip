/** The `PlanStore` in files, one per note, for a CLI: each call is a process of its own (ATIP-0041 1.6). */
import * as NodeFileSystem from "@effect/platform-node-shared/NodeFileSystem";
import * as NodePath from "@effect/platform-node-shared/NodePath";
import { Data, Effect, FileSystem, Layer, Option, Path } from "effect";
import * as SecureRandom from "effect/crypto/SecureRandom";
import { StoreFailure } from "./core.ts";
import type { PlanStore } from "./plan-memory.ts";

/** A `directory` under `.git/`: what follows `.git` in it. */
const UNDER_GIT = /^(?:\.\/)?\.git(?:\/(.*))?$/;

/** A note cannot be written: its directory is under `.git/`, and no repository is around the working directory. */
class NoRepository extends Data.TaggedError("NoRepository")<{ readonly message: string }> {}

/**
 * Where `directory` is. `.git/…` lies in the git directory of the repository around the working directory, which in a
 * linked worktree or a submodule is the one the file `.git` names; `undefined` where no repository is around.
 */
const placeOf = Effect.fn("atip.plans.place")(function* (directory: string) {
  const under = UNDER_GIT.exec(directory);
  if (under === null) return directory;
  const files = yield* FileSystem.FileSystem;
  const path = yield* Path.Path;
  const rest = under[1] ?? "";
  let at = process.cwd();
  for (;;) {
    const dot = path.join(at, ".git");
    // failure-policy: a `.git` that cannot be read is none here; the search goes on to the parent directory
    const found = Option.getOrUndefined(yield* Effect.option(files.stat(dot)));
    if (found?.type === "Directory") return path.join(dot, rest);
    if (found?.type === "File") {
      const named = /^gitdir: (.*\S)/m.exec(yield* files.readFileString(dot))?.[1];
      return named === undefined ? undefined : path.join(path.resolve(at, named), rest);
    }
    const parent = path.dirname(at);
    if (parent === at) return undefined;
    at = parent;
  }
});

/** The text of the note at `file`, none where it cannot be read. */
const textOf = Effect.fn("atip.plans.text")(function* (file: string) {
  const files = yield* FileSystem.FileSystem;
  // failure-policy: a note that cannot be read is none: the commit then needs its `planDigest`
  return yield* files.readFileString(file).pipe(Effect.orElseSucceed(() => undefined));
});

const read = Effect.fn("atip.plans.read")(function* (directory: string, key: string) {
  const path = yield* Path.Path;
  const place = yield* placeOf(directory);
  return place === undefined ? undefined : yield* textOf(path.join(place, key));
});

const write = Effect.fn("atip.plans.write")(function* (
  directory: string,
  key: string,
  digest: string,
) {
  const files = yield* FileSystem.FileSystem;
  const path = yield* Path.Path;
  const place = yield* placeOf(directory);
  if (place === undefined)
    return yield* new NoRepository({ message: `no repository is around to hold ${directory}` });
  yield* files.makeDirectory(place, { recursive: true, mode: 0o700 });
  const written = path.join(place, `${key}.${SecureRandom.uuidV4Unsafe()}`);
  yield* files.writeFileString(written, digest, { mode: 0o600 });
  yield* files.rename(written, path.join(place, key));
});

const take = Effect.fn("atip.plans.take")(function* (directory: string, key: string) {
  const files = yield* FileSystem.FileSystem;
  const path = yield* Path.Path;
  const place = yield* placeOf(directory);
  if (place === undefined) return undefined;
  const taken = path.join(place, `${key}.${SecureRandom.uuidV4Unsafe()}`);
  // failure-policy: no note to take, or one a concurrent call took first: there is none for this call
  const moved = yield* Effect.option(files.rename(path.join(place, key), taken));
  if (Option.isNone(moved)) return undefined;
  const digest = yield* textOf(taken);
  // failure-policy: a taken note left behind is read by no one: its name is new
  yield* Effect.catch(files.remove(taken, { force: true }), () => Effect.void);
  return digest;
});

/** The file system and paths of the Node or Bun process. */
const platform = Layer.merge(NodeFileSystem.layer, NodePath.layer);

const onDisk = <A, E>(
  effect: Effect.Effect<A, E, FileSystem.FileSystem | Path.Path>,
): Effect.Effect<A, StoreFailure> =>
  Effect.provide(effect, platform).pipe(Effect.mapError((cause) => new StoreFailure({ cause })));

/**
 * The notes under `directory`, readable by their owner alone. A note is written beside its file and renamed over it, and
 * taken by renaming it away, so that processes that share the directory see a whole note or none. A directory that cannot
 * hold notes remembers nothing: `read` and `take` find none, so a commit with its digest still runs, and `write` fails,
 * so the commit step keeps the digest.
 */
export const filePlanStore = (directory: string): PlanStore => ({
  read: (key) => onDisk(read(directory, key)),
  write: (key, digest) => onDisk(write(directory, key, digest)),
  take: (key) => onDisk(take(directory, key)),
});
