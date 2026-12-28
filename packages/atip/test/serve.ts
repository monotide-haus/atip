#!/usr/bin/env bun
/**
 * `acme` (test/acme.ts) served by the package's adapters: the subject of the cross-implementation runs of `atip check`
 * (the checker of crates/atip-check against the TypeScript adapters). The world is the one every recorded session of
 * examples starts from, kept in memory for the life of the process; `ACME_WORKER` (`done`, `failed` or `timeout`) is
 * how the deploy worker ends a deployment waited on, the fixture's `worker` for `L2.work`.
 *
 * - `serve.ts http`: `fetchHandler` behind `Bun.serve` on a free port of the loopback interface under the base `/api`;
 *   it prints its base URL once it listens. `Authorization: Bearer example-token` is the credential, and `schema`,
 *   `skills.list` and `skills.get` answer without one.
 * - `serve.ts mcp`: `mcpHandler` over stdio (newline-delimited JSON-RPC on stdin and stdout).
 *
 *   atip check --bin packages/atip/test/serve.ts --binding http --fixture packages/atip/test/acme.fixture.json --deep
 *   atip check --bin packages/atip/test/serve.ts --binding mcp --fixture packages/atip/test/acme.fixture.json --deep
 */
import { writeSync } from "node:fs";
import { Effect, Stream } from "effect";
import { fetchHandler, toWebHandler, mcpHandler } from "../src/index.ts";
import { acme } from "./acme.ts";
import { newWorld, type WorkerOutcome } from "./acme-common.ts";
import { plain } from "./support.ts";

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
const world = () => newWorld(worker as WorkerOutcome | undefined);

const binding = process.argv[2];

if (binding === "http") {
  const credential = "Bearer example-token";
  const handler = toWebHandler(
    fetchHandler(acme(world()), {
      base: "/api",
      open: ["schema", "skills.list", "skills.get"],
      challenge: 'Bearer realm="acme"',
      authenticate: plain((request) => {
        const presented = request.headers.get("authorization");
        if (presented === null)
          return { missing: { message: "the request has no credential", reason: "MISSING" } };
        return presented === credential
          ? { caller: "example" }
          : { refused: { message: "the credential is not one acme issued", reason: "INVALID" } };
      }),
    }),
  );
  const server = Bun.serve({ hostname: "127.0.0.1", port: 0, fetch: handler });
  // written at once: the checker reads the base URL from this line, and console.log to a pipe may wait in a buffer
  writeSync(1, `acme serves ${server.url.origin}/api\n`);
} else if (binding === "mcp") {
  // each message is written at once: the checker waits for the response line of every request
  await Effect.runPromise(
    mcpHandler(acme(world()), { stdio: true }).serveStdio(
      Stream.fromReadableStream({ evaluate: () => Bun.stdin.stream(), onError: (error) => error }),
      (line) => Effect.sync(() => void writeSync(1, line)),
    ),
  );
} else {
  process.stderr.write("usage: serve.ts http|mcp\n");
  process.exit(2);
}
