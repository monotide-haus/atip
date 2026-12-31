/**
 * A refusal the package produces (input validation, framing, the binding) repeats nothing the caller sent (ATIP-0006 1.1):
 * no `received`, and no value in `message`, `hint`, `suggestions` or `details[]`. Each case sends a sentinel where a
 * caller could put a secret and asserts it is in neither the bytes of the answer nor anything `observe` is told.
 * A caller's key can name where a fault is (`field` is a pointer), so a case that sends a key says so and leaves `field` out.
 */
import { describe, expect, test } from "bun:test";
import { Effect } from "effect";
import { z } from "zod";
import {
  defineOperation,
  defineTool,
  fetchHandler,
  toWebHandler,
  type JsonObject,
  mcpHandler,
  memoryIdempotencyStore,
  type Observation,
  report,
  runCli,
} from "../src/index.ts";
import { jsonArgument, reserved } from "../src/zod.ts";
import { acme } from "./acme.ts";
import { noFile, told } from "./support.ts";

const SENTINEL = "s3cr3t-Zq9!Xk";
/** A plan digest the caller sends: well formed, so only the staleness refuses it. */
const DIGEST = `sha256:${"c0ffee".repeat(10)}c0ff`;

/** The text with every `field` member left out: where a caller's own key says where the fault is. */
const withoutFields = (text: string): string =>
  JSON.stringify(JSON.parse(text), (key, value: unknown) => (key === "field" ? undefined : value));

const expectNoEcho = (text: string, keyed = false) => {
  const seen = keyed ? withoutFields(text) : text;
  expect(seen).not.toContain(SENTINEL);
  expect(seen).not.toContain(DIGEST);
  expect(text).not.toContain('"received"');
};

const cli = async (argv: ReadonlyArray<string>) => {
  let out = "";
  const exit = await Effect.runPromise(
    runCli(acme(), argv, {
      env: {},
      stdinIsTty: false,
      readStdin: Effect.sync(() => new Uint8Array()),
      readFile: noFile,
      stdout: told((chunk) => {
        out += typeof chunk === "string" ? chunk : new TextDecoder().decode(chunk);
      }),
      stderr: told((chunk) => {
        out += chunk;
      }),
    }),
  );
  return { exit, out };
};

describe("CLI", () => {
  const words: ReadonlyArray<readonly [string, ReadonlyArray<string>, boolean?]> = [
    ["a positional id", ["members", "get", SENTINEL]],
    ["an integer word", ["members", "list", "-t", "core", `--limit=${SENTINEL}`]],
    ["a JSON word", ["members", "list", "-t", "core", `--where=${SENTINEL}`]],
    [
      "an option the operation does not have",
      ["members", "list", "-t", "core", `--bogus=${SENTINEL}`],
    ],
    ["a field path", ["members", "list", "-t", "core", `--fields=${SENTINEL}`]],
    [
      "an operator of a condition",
      ["members", "list", "-t", "core", `--where={"name":{"$lt":"${SENTINEL}"}}`],
    ],
    [
      "a field of a condition",
      ["members", "list", "-t", "core", `--where={"${SENTINEL}":"Ada"}`],
      true,
    ],
    [
      "a bare value of a typed field",
      ["members", "list", "-t", "core", `--where={"active":"${SENTINEL}"}`],
    ],
    [
      "a list of an enum field",
      ["members", "list", "-t", "core", `--where={"profile.timezone":{"$in":["${SENTINEL}"]}}`],
    ],
    ["a sort path", ["members", "list", "-t", "core", `--sort=${SENTINEL}`]],
    ["a relation", ["members", "list", "-t", "core", `--include={"${SENTINEL}":{}}`], true],
    ["a word that names no operation", [SENTINEL]],
    ["a verb that names no operation", ["members", SENTINEL]],
    ["an operand", ["members", "list", "-t", "core", "--", SENTINEL]],
    [
      "a value in --input that differs from a flag",
      ["members", "list", "-t", "core", `--input={"team":"${SENTINEL}"}`],
    ],
    [
      "a control argument in --input",
      ["members", "list", `--input={"team":"core","limit":"${SENTINEL}"}`],
    ],
    [
      "an unknown key in --input",
      ["members", "list", `--input={"team":"core","${SENTINEL}":1}`],
      true,
    ],
    ["an element of a batch", ["members", "tag", `--input=[{"id":"7","tag":"${SENTINEL}"}]`]],
  ];
  for (const [name, argv, keyed] of words)
    for (const json of [true, false])
      test(`${name} is not echoed${json ? "" : " in text mode"}`, async () => {
        const run = await cli(json ? [...argv, "--json"] : argv);
        expect(run.exit).not.toBe(0);
        if (json) expectNoEcho(run.out, keyed);
        else
          expect(keyed ? run.out.replaceAll(`/${SENTINEL}`, "") : run.out).not.toContain(SENTINEL);
      });
});

describe("HTTP", () => {
  const events: Array<Omit<Observation, "request">> = [];
  const fetch = toWebHandler(
    fetchHandler(acme(), {
      base: "/api",
      observe: told((observation) => {
        const { request, ...event } = observation;
        void request;
        events.push(event);
      }),
    }),
  );
  const cases: ReadonlyArray<
    readonly [string, string, string, string?, Record<string, string>?, boolean?]
  > = [
    ["a path segment", "GET", `/api/v1/members/${SENTINEL}`],
    ["a path that names nothing", "GET", `/api/v1/${SENTINEL}`],
    [
      "a member of the body",
      "QUERY",
      "/api/v1/members",
      JSON.stringify({ team: "core", limit: SENTINEL }),
    ],
    [
      "an undeclared member of the body",
      "QUERY",
      "/api/v1/members",
      JSON.stringify({ team: "core", bogus: SENTINEL }),
    ],
    [
      "a key of the body",
      "QUERY",
      "/api/v1/members",
      JSON.stringify({ team: "core", [SENTINEL]: true }),
      {},
      true,
    ],
    [
      "an operator of a condition",
      "QUERY",
      "/api/v1/members",
      JSON.stringify({ team: "core", where: { name: { $lt: SENTINEL } } }),
    ],
    [
      "a field of a condition",
      "QUERY",
      "/api/v1/members",
      JSON.stringify({ team: "core", where: { [SENTINEL]: "Ada" } }),
      {},
      true,
    ],
    [
      "a bare value of a typed field",
      "QUERY",
      "/api/v1/members",
      JSON.stringify({ team: "core", where: { active: SENTINEL } }),
    ],
    [
      "a list of an enum field",
      "QUERY",
      "/api/v1/members",
      JSON.stringify({ team: "core", where: { "profile.timezone": { $in: [SENTINEL] } } }),
    ],
    ["a sort path", "QUERY", "/api/v1/members", JSON.stringify({ team: "core", sort: [SENTINEL] })],
    [
      "a field path",
      "QUERY",
      "/api/v1/members",
      JSON.stringify({ team: "core", fields: [SENTINEL] }),
    ],
    [
      "a field path of a relation",
      "QUERY",
      "/api/v1/members",
      JSON.stringify({ team: "core", include: { owners: { fields: [SENTINEL] } } }),
    ],
    [
      "a value of the query string",
      "QUERY",
      `/api/v1/members?limit=${SENTINEL}`,
      JSON.stringify({ team: "core" }),
    ],
    [
      "a name of the query string",
      "QUERY",
      `/api/v1/members?${SENTINEL}=1`,
      JSON.stringify({ team: "core" }),
    ],
    ["a cursor", "QUERY", `/api/v1/members?cursor=${SENTINEL}`, JSON.stringify({ team: "core" })],
    ["a body that is not JSON", "POST", "/api/v1/deploys", `{"environment":"${SENTINEL}`],
    ["a body that is not an object", "POST", "/api/v1/deploys", JSON.stringify([SENTINEL])],
    [
      "a body that carries an argument of the path",
      "POST",
      "/api/v1/members/7/tag",
      JSON.stringify({ id: SENTINEL, tag: "admin" }),
    ],
    [
      "an Idempotency-Key that is no quoted string",
      "POST",
      "/api/v1/deploys",
      JSON.stringify({ environment: "production" }),
      { "idempotency-key": SENTINEL },
    ],
    [
      "an Idempotency-Key that breaks the pattern",
      "POST",
      "/api/v1/deploys",
      JSON.stringify({ environment: "production" }),
      { "idempotency-key": `"${SENTINEL} "` },
    ],
    [
      "a stale plan digest",
      "POST",
      "/api/v1/members/prune",
      JSON.stringify({ team: "core", before: "2020-01-01", commit: true, planDigest: DIGEST }),
    ],
  ];
  for (const [name, method, path, body, headers, keyed] of cases)
    test(`${name} is not echoed`, async () => {
      events.length = 0;
      const answer = await fetch(
        new Request(`https://acme.example${path}`, {
          method,
          headers: { "content-type": "application/json", ...headers },
          ...(body === undefined ? {} : { body }),
        }),
      );
      expect(answer.status).toBeGreaterThanOrEqual(400);
      expectNoEcho(await answer.text(), keyed);
      expect(events).toHaveLength(1);
      expect(events[0]?.error).toBeUndefined();
      const told = JSON.stringify(events);
      expect(keyed ? told.replaceAll(SENTINEL, "") : told).not.toContain(SENTINEL);
    });
});

describe("MCP", () => {
  const mcp = mcpHandler(acme(), { stdio: true });
  const META = {
    "io.modelcontextprotocol/protocolVersion": "2026-07-28",
    "io.modelcontextprotocol/clientCapabilities": {},
    "io.modelcontextprotocol/clientInfo": { name: "test", version: "1.0.0" },
  };
  const call = async (name: string, toolArguments: unknown) =>
    JSON.stringify(
      await Effect.runPromise(
        mcp.handle({
          jsonrpc: "2.0",
          id: 1,
          method: "tools/call",
          params: { name, arguments: toolArguments, _meta: META },
        }),
      ),
    );
  const cases: ReadonlyArray<readonly [string, string, unknown, boolean?]> = [
    ["a tool that is none of the three", SENTINEL, { operation: "members.list" }],
    ["an operation that is no string", "read", { operation: { name: SENTINEL } }],
    ["an operation that names nothing", "read", { operation: SENTINEL }],
    [
      "an operation of another effect's tool",
      "write",
      { operation: "members.get", arguments: { id: SENTINEL } },
    ],
    ["arguments that are a string", "read", { operation: "members.get", arguments: SENTINEL }],
    ["arguments that are a list", "read", { operation: "members.get", arguments: [SENTINEL] }],
    [
      "arguments over input.maxBytes",
      "read",
      { operation: "members.get", arguments: { id: "7", x: SENTINEL.repeat(5000) } },
    ],
    ["a value of the arguments", "read", { operation: "members.get", arguments: { id: SENTINEL } }],
    [
      "an undeclared argument",
      "read",
      { operation: "members.list", arguments: { team: "core", bogus: SENTINEL } },
    ],
    [
      "a key of the arguments",
      "read",
      { operation: "members.list", arguments: { team: "core", [SENTINEL]: true } },
      true,
    ],
    [
      "an integer",
      "read",
      { operation: "members.list", arguments: { team: "core", limit: SENTINEL } },
    ],
    [
      "an operator of a condition",
      "read",
      {
        operation: "members.list",
        arguments: { team: "core", where: { name: { $lt: SENTINEL } } },
      },
    ],
    [
      "a bare value of a typed field",
      "read",
      { operation: "members.list", arguments: { team: "core", where: { active: SENTINEL } } },
    ],
    [
      "a field path",
      "read",
      { operation: "members.list", arguments: { team: "core", fields: [SENTINEL] } },
    ],
    [
      "a value of a tagged member",
      "write",
      { operation: "members.tag", arguments: { id: "7", tag: SENTINEL } },
    ],
    [
      "a stale plan digest",
      "destructive",
      {
        operation: "members.prune",
        arguments: { team: "core", before: "2020-01-01", commit: true, planDigest: DIGEST },
      },
    ],
  ];
  for (const [name, tool, toolArguments, keyed] of cases)
    test(`${name} is not echoed`, async () => {
      const text = await call(tool, toolArguments);
      expect(text).toContain("error");
      // a text block holds the envelope as JSON text, so a pointer inside it is escaped once more
      const seen = keyed ? text.replaceAll(`/${SENTINEL}`, "") : text;
      expect(seen).not.toContain(SENTINEL);
      expect(text).not.toContain(DIGEST);
      expect(text).not.toContain("received");
    });
});

describe("the core", () => {
  const tool = acme();
  const defects: Array<unknown> = [];
  const context = { defect: told((error: unknown) => defects.push(error)) };

  test("a batch element is refused by its index and says nothing of its value", async () => {
    const answer = JSON.stringify(
      await Effect.runPromise(
        tool.handleBatch("members.tag", [
          { id: "7", tag: "ok" },
          { id: "8", tag: SENTINEL },
          { id: SENTINEL, tag: "ok" },
        ]),
      ),
    );
    expectNoEcho(answer);
  });

  test("a control argument is refused by its name", async () => {
    for (const toolArguments of [
      { team: "core", cursor: SENTINEL },
      { team: "core", limit: SENTINEL },
      { team: "core", all: SENTINEL },
      { team: "core", fields: [SENTINEL] },
      { id: SENTINEL, wait: SENTINEL },
    ])
      for (const operation of ["members.list", "deploys.get"])
        expectNoEcho(
          JSON.stringify(
            await Effect.runPromise(
              tool.handle("http", { operation, arguments: toolArguments }, context),
            ),
          ),
        );
    expect(defects).toEqual([]);
  });
});

describe("a nested argument", () => {
  const log: Array<unknown> = [];
  const vault = defineTool({
    name: "vault",
    version: "1.0.0",
    level: "L1",
    surface: "v1",
    idempotency: memoryIdempotencyStore(),
    operations: [
      defineOperation(
        {
          operation: "store",
          summary: "Store a note on a host",
          effect: "write",
          idempotency: "replay-safe",
          input: z.object({
            idempotencyKey: reserved.idempotencyKey,
            host: jsonArgument({
              type: "object",
              properties: {
                name: { type: "string", maxLength: 8 },
                harness: { enum: ["alpha", "beta"] },
              },
              required: ["name", "harness"],
              additionalProperties: false,
            }).meta({ description: "Where the note is kept" }),
            note: z.string().max(5).optional().describe("The note"),
          }),
          outputs: [report("Stored", z.object({ stored: z.boolean() }))],
          examples: [{ host: { name: "h", harness: "alpha" } }],
        },
        ({ input }) => Effect.sync(() => (log.push(input), { stored: true })),
      ),
    ],
  });
  const refused = async (toolArguments: unknown) => {
    const answer = await Effect.runPromise(
      vault.handle("http", { operation: "store", arguments: toolArguments }),
    );
    if (answer.kind !== "envelope") throw new Error("a stream");
    return answer.envelope as { error: JsonObject };
  };

  test("a member of a nested object is the field, with the reason of that member", async () => {
    const wrong = await refused({ host: { name: "h", harness: SENTINEL } });
    expect(wrong.error).toMatchObject({
      code: "INPUT_INVALID",
      reason: "INVALID_VALUE",
      field: "/host/harness",
    });
    const missing = await refused({ host: { name: "h" } });
    expect(missing.error).toMatchObject({
      code: "INPUT_INVALID",
      reason: "MISSING_ARGUMENT",
      field: "/host/harness",
    });
    const long = await refused({ host: { name: SENTINEL, harness: "alpha" } });
    expect(long.error).toMatchObject({
      code: "INPUT_INVALID",
      reason: "INVALID_VALUE",
      field: "/host/name",
    });
    const notObject = await refused({ host: SENTINEL });
    // the message names the member as the schema spells it: no space between the argument and `.harness`
    expect((wrong.error as { message: string }).message).toBe(
      "host.harness must be one of alpha, beta",
    );
    expect(notObject.error).toMatchObject({
      code: "INPUT_INVALID",
      reason: "INVALID_VALUE",
      field: "/host",
    });
    for (const answer of [wrong, missing, long, notObject]) expectNoEcho(JSON.stringify(answer));
    expect(log).toEqual([]);
  });

  test("a key that was used with other arguments is refused without naming the key", async () => {
    const first = await Effect.runPromise(
      vault.handle("http", {
        operation: "store",
        arguments: { idempotencyKey: SENTINEL, host: { name: "h", harness: "alpha" } },
      }),
    );
    expect(first.kind === "envelope" && first.envelope["ok"]).toBe(true);
    const conflict = await refused({
      idempotencyKey: SENTINEL,
      host: { name: "h", harness: "beta" },
    });
    expect(conflict.error).toMatchObject({
      code: "IDEMPOTENCY_KEY_CONFLICT",
      field: "/idempotencyKey",
    });
    expectNoEcho(JSON.stringify(conflict));
  });
});
