#!/usr/bin/env -S BUN_RUNTIME_TRANSPILER_CACHE_PATH=0 bun
/**
 * `acme` (test/acme.ts) on the CLI binding through `runCli`: the subject of the CLI run of `atip check` (the checker of
 * crates/atip-check against the TypeScript adapters). Each call is a process, so what the calls share lives in the
 * working directory: the world in `acme-world.json` (written only when a call changed it), and the idempotency keys
 * as one file per key, `acme-key-<hash>.json`, each an `IdempotencyRow`: a store shared by processes, as core.ts
 * describes it. `ACME_WORKER` is how the deploy worker ends a deployment waited on, as for test/serve.ts. Bun keeps no
 * transpiler cache (the shebang), so that a call that changes nothing leaves `HOME` as it was.
 *
 *   atip check --bin packages/atip/test/cli.ts --fixture packages/atip/test/acme.fixture.json --deep
 */
import { Effect } from "effect";
import { createHash } from "node:crypto";
import {
  existsSync,
  linkSync,
  readFileSync,
  renameSync,
  rmSync,
  statSync,
  unlinkSync,
  writeFileSync,
} from "node:fs";
import {
  type HeldOutcome,
  type IdempotencyRow,
  type IdempotencyStore,
  runCli,
} from "../src/index.ts";
import { acme } from "./acme.ts";
import { type AcmeWorld, newWorld, type WorkerOutcome } from "./acme-common.ts";

const OUTCOMES: ReadonlyArray<string> = [
  "done",
  "failed",
  "timeout",
] satisfies ReadonlyArray<WorkerOutcome>;
const worker = process.env["ACME_WORKER"];
if (worker !== undefined && !OUTCOMES.includes(worker)) {
  process.stderr.write(`ACME_WORKER is one of ${OUTCOMES.join(", ")}\n`);
  process.exit(2);
}

// ---------------------------------------------------------------------------------------------------- the world

const WORLD = "acme-world.json";
interface Saved {
  readonly tagged: ReadonlyArray<readonly [string, ReadonlyArray<string>]>;
  readonly prunes: number;
  readonly canaryRecorded: number;
}
const saved = (world: AcmeWorld): string =>
  JSON.stringify({
    tagged: [...world.tagged],
    prunes: world.prunes,
    canaryRecorded: world.canaryRecorded,
  } satisfies Saved);
const load = (): AcmeWorld => {
  const world = newWorld(worker as WorkerOutcome | undefined);
  if (!existsSync(WORLD)) return world;
  const kept = JSON.parse(readFileSync(WORLD, "utf8")) as Saved;
  return {
    ...world,
    tagged: new Map(kept.tagged),
    prunes: kept.prunes,
    canaryRecorded: kept.canaryRecorded,
  };
};

/** Writes `text` to `path` whole: a reader sees the old file or the new one. */
const writeWhole = (path: string, text: string): void => {
  const temporary = `${path}.${process.pid}.tmp`;
  writeFileSync(temporary, text);
  renameSync(temporary, path);
};

// ---------------------------------------------------------------------------------------------------- the keys

/** How long a row stays in flight before the request that holds it is taken for dead (its work may have started). */
const IN_FLIGHT_MS = 30_000;
/** How long a claim lock may stand before the claimer is taken for dead. */
const CLAIM_MS = 5_000;

const fileStore = (): IdempotencyStore => {
  const pathOf = (scope: string) =>
    `acme-key-${createHash("sha256").update(scope).digest("hex").slice(0, 32)}.json`;
  const read = (scope: string): IdempotencyRow | undefined => {
    try {
      return JSON.parse(readFileSync(pathOf(scope), "utf8")) as IdempotencyRow;
    } catch {
      return undefined;
    }
  };
  const write = (row: IdempotencyRow) => writeWhole(pathOf(row.scope), JSON.stringify(row));
  const olderThan = (path: string, ms: number): boolean => {
    try {
      return Date.now() - statSync(path).mtimeMs > ms;
    } catch {
      return false;
    }
  };
  /** The row's state, an in-flight row whose request is taken for dead read as unknown. */
  const stateOf = (scope: string, row: IdempotencyRow): IdempotencyRow["state"] =>
    row.state === "in-flight" && olderThan(pathOf(scope), IN_FLIGHT_MS) ? "unknown" : row.state;
  /** The row's outcome once it leaves in-flight. */
  const watch = Effect.fnUntraced(function* (scope: string): Effect.fn.Return<HeldOutcome> {
    for (;;) {
      const row = read(scope);
      if (row === undefined) return { state: "released" };
      if (row.state === "settled" && row.answer !== undefined)
        return { state: "settled", answer: row.answer };
      if (stateOf(scope, row) === "unknown") return { state: "unknown" };
      yield* Effect.sleep("20 millis");
    }
  });
  /** Links a file written whole beside `path` into it: `false` when `path` is there already. */
  const create = (path: string, text: string): boolean => {
    const temporary = `${path}.${process.pid}.tmp`;
    writeFileSync(temporary, text);
    try {
      linkSync(temporary, path);
      return true;
    } catch {
      return false;
    } finally {
      unlinkSync(temporary);
    }
  };
  return {
    reserve: (scope, fingerprint) =>
      Effect.sync(() => {
        if (
          create(
            pathOf(scope),
            JSON.stringify({ scope, fingerprint, state: "in-flight" } satisfies IdempotencyRow),
          )
        )
          return { kind: "reserved" };
        const row = read(scope);
        if (row === undefined)
          return { kind: "held", fingerprint, outcome: Effect.succeed({ state: "released" }) };
        return { kind: "held", fingerprint: row.fingerprint, outcome: watch(scope) };
      }),
    claim: Effect.fnUntraced(function* (scope) {
      // one claimer at a time holds the claim lock; under it, an unknown row becomes in-flight again
      const lock = `${pathOf(scope)}.claim`;
      if (olderThan(lock, CLAIM_MS)) rmSync(lock, { force: true });
      if (!create(lock, String(process.pid))) {
        yield* Effect.sleep("5 millis");
        return false;
      }
      try {
        const row = read(scope);
        if (row === undefined || stateOf(scope, row) !== "unknown") return false;
        write({ scope: row.scope, fingerprint: row.fingerprint, state: "in-flight" });
        return true;
      } finally {
        unlinkSync(lock);
      }
    }),
    settle: (scope, answer) =>
      Effect.sync(() => {
        const row = read(scope);
        if (row !== undefined) write({ ...row, state: "settled", answer });
      }),
    release: (scope) => Effect.sync(() => rmSync(pathOf(scope), { force: true })),
    markUnknown: (scope) =>
      Effect.sync(() => {
        const row = read(scope);
        if (row?.state === "in-flight") write({ ...row, state: "unknown" });
      }),
  };
};

// ---------------------------------------------------------------------------------------------------- the call

const world = load();
const before = saved(world);
process.exitCode = await Effect.runPromise(runCli(acme(world, fileStore()), process.argv.slice(2)));
if (saved(world) !== before) writeWhole(WORLD, saved(world));
