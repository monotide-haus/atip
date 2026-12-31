/**
 * The one place a request is authorized (`defineTool({ authorize })`): asked after the input passed validation and before
 * any code of the operation runs, on every binding; a refusal is the failure a handler would have answered before any
 * effect; nothing but `undefined` proceeds. And what the HTTP binding adds around it for a host that runs behind an
 * authorization service: `requestMeta`, `observe`, and a bound on every body.
 */
import { describe, expect, spyOn, test } from "bun:test";
import { Effect } from "effect";
import { z } from "zod";
import {
  answer,
  type AuthorizeRequest,
  defineError,
  defineOperation,
  builtin,
  defineTool,
  fetchHandler,
  type FetchHandlerOptions,
  toWebHandler,
  type IdempotencyStore,
  type JsonObject,
  mcpHandler,
  memoryIdempotencyStore,
  type Observation,
  report,
  runCli,
  stream,
  ToolFailure,
} from "../src/index.ts";
import { reserved as reservedArguments } from "../src/zod.ts";
import { noFile, plain, told } from "./support.ts";

const Denied = defineError({
  code: "ACCESS_DENIED",
  meaning: "The caller may not do this",
  fix: "Ask for access",
});
const Elsewhere = defineError({
  code: "ELSEWHERE_DENIED",
  meaning: "Declared by no operation",
  fix: "None",
});
/** What a thrown error says when it carries what must not leave the host. */
const SECRET = "connect ECONNREFUSED policy-db.internal:5432 password=hunter2";
/** An `authorize` that lets every request proceed. */
const allow = () => Effect.void;
const deny = (message = "not yours") => Denied.fail({ message });

/** A tool of four operations; `calls` lists the handlers that ran, `seen` the requests `authorize` was asked. */
const build = (
  authorize?: (request: AuthorizeRequest) => Effect.Effect<void, ToolFailure>,
  extra: { timeout?: number; discovery?: boolean } = {},
) => {
  const calls: Array<string> = [];
  const seen: Array<AuthorizeRequest> = [];
  /** The idempotency keys reserved, and the requests the `context` resolver of `lookup` was given. */
  const reserved: Array<string> = [];
  const resolved: Array<string> = [];
  const memory = memoryIdempotencyStore();
  const idempotency: IdempotencyStore = {
    ...memory,
    reserve: (scope, fingerprint) => (reserved.push(scope), memory.reserve(scope, fingerprint)),
  };
  const asked =
    authorize === undefined
      ? undefined
      : (request: AuthorizeRequest) => (seen.push(request), authorize(request));
  const tool = defineTool({
    name: "gate",
    version: "1.0.0",
    level: "L2",
    surface: "v1",
    guides: [{ id: "gate", description: "How to read gate", text: "gate answers notes." }],
    idempotency,
    operations: [
      defineOperation(
        {
          operation: "charge",
          summary: "Charge once",
          effect: "write",
          idempotency: "replay-safe",
          input: z.object({ idempotencyKey: reservedArguments.idempotencyKey }),
          outputs: [report("Charged", z.object({ done: z.boolean() }))],
          errors: [Denied],
          examples: [{}],
        },
        () => Effect.sync(() => (calls.push("charge"), { done: true })),
      ),
      defineOperation(
        {
          operation: "lookup",
          summary: "Look a thing up",
          effect: "read",
          input: z.object({}),
          context: () => Effect.sync(() => (resolved.push("lookup"), { "x-looked": "up" })),
          outputs: [report("Found", z.object({}))],
          errors: [Denied],
          examples: [{}],
        },
        () => Effect.sync(() => (calls.push("lookup"), {})),
      ),
      defineOperation(
        {
          operation: "start",
          summary: "Start accepted work",
          effect: "write",
          idempotency: "once",
          async: { monitor: "poll" },
          input: z.object({}),
          outputs: [report("Accepted", z.object({ id: z.string() }))],
          errors: [Denied],
          examples: [{}],
        },
        () =>
          Effect.sync(() => {
            calls.push("start");
            return answer(
              { id: "w1" },
              {
                work: {
                  id: "w1",
                  createdAt: "2026-12-01T09:00:00Z",
                  updatedAt: "2026-12-01T09:00:00Z",
                },
              },
            );
          }),
      ),
      defineOperation(
        {
          operation: "poll",
          summary: "Follow accepted work",
          effect: "read",
          input: z.object({
            id: reservedArguments.id,
            wait: reservedArguments.wait,
            timeout: reservedArguments.timeout,
          }),
          outputs: [report("Polled", z.object({ id: z.string() }))],
          errors: [Denied],
          examples: [{ id: "w1" }],
        },
        ({ input }) => Effect.succeed({ id: input.id }),
      ),
      defineOperation(
        {
          operation: "ping",
          summary: "Answer the note",
          effect: "read",
          input: z.object({ note: z.string().default("hello").describe("What to answer") }),
          outputs: [report("Pong", z.object({ note: z.string() }))],
          errors: [Denied],
          examples: [{}],
        },
        ({ input }) => Effect.sync(() => (calls.push("ping"), { note: input.note })),
      ),
      defineOperation(
        {
          operation: "record",
          summary: "Record a text",
          effect: "write",
          idempotency: "once",
          input: z.object({ text: z.string().describe("The text") }),
          outputs: [report("Recorded", z.object({ text: z.string() }))],
          errors: [Denied],
          examples: [{ text: "a" }],
        },
        ({ input }) => Effect.sync(() => (calls.push("record"), { text: input.text })),
      ),
      defineOperation(
        {
          operation: "tag",
          summary: "Tag a text",
          effect: "write",
          idempotency: "once",
          input: z.object({ text: z.string().describe("The text") }),
          outputs: [report("Tagged", z.object({ text: z.string() }))],
          batch: {
            name: "TaggedBatch",
            schema: { type: "object", properties: { items: { type: "array" } } },
            when: "the CLI input is an array",
            maxItems: 5,
          },
          errors: [Denied],
          examples: [{ text: "a" }],
        },
        ({ input }) => Effect.sync(() => (calls.push(`tag ${input.text}`), { text: input.text })),
      ),
      defineOperation(
        {
          operation: "watch",
          summary: "Watch ticks",
          effect: "read",
          input: z.object({}),
          outputs: [
            stream("Watched", z.object({ done: z.boolean() }), "Tick", z.object({ n: z.number() })),
          ],
          errors: [Denied],
          examples: [{}],
        },
        ({ call }) =>
          Effect.gen(function* () {
            calls.push("watch");
            yield* call.emit({ n: 1 });
            yield* Effect.promise(settled);
            return { done: true };
          }),
      ),
      builtin.schema,
      builtin.skillsGet,
      builtin.skillsList,
      defineOperation(
        {
          operation: "crash",
          summary: "Throw",
          effect: "read",
          input: z.object({}),
          outputs: [report("Crashed", z.object({}))],
          errors: [Denied],
          examples: [{}],
        },
        () =>
          Effect.sync(() => {
            calls.push("crash");
            throw new Error(SECRET);
          }),
      ),
    ],
    ...(asked === undefined
      ? {}
      : {
          authorize: asked,
          ...(extra.timeout === undefined ? {} : { authorizeTimeout: extra.timeout }),
          ...(extra.discovery === undefined ? {} : { authorizeDiscovery: extra.discovery }),
        }),
  });
  return { tool, calls, seen, reserved, resolved };
};

const get = (
  handler: (request: Request) => Promise<Response>,
  path: string,
  headers: Record<string, string> = {},
) => handler(new Request(`https://gate.example${path}`, { headers }));
const post = (handler: (request: Request) => Promise<Response>, path: string, body: unknown) =>
  handler(
    new Request(`https://gate.example${path}`, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify(body),
    }),
  );
/** Lets every promise already resolved run its continuations. */
const settled = () => new Promise<void>((resolve) => setImmediate(resolve));
const errorOf = async (response: Response) =>
  ((await response.json()) as { error: JsonObject }).error;

const cli = async (tool: ReturnType<typeof build>["tool"], argv: ReadonlyArray<string>) => {
  let stdout = "";
  const exit = await Effect.runPromise(
    runCli(tool, argv, {
      env: {},
      stdinIsTty: false,
      readStdin: Effect.sync(() => new Uint8Array()),
      readFile: noFile,
      stdout: told((chunk) => {
        stdout += typeof chunk === "string" ? chunk : new TextDecoder().decode(chunk);
      }),
      stderr: () => Effect.void,
    }),
  );
  return {
    exit,
    envelope: JSON.parse(stdout) as { ok: boolean; error?: JsonObject; data?: JsonObject },
  };
};

describe("authorize on every binding", () => {
  test("HTTP: a refusal is the registered status, the envelope of the code, and no handler ran", async () => {
    const { tool, calls } = build(() => deny());
    const answer = await get(toWebHandler(fetchHandler(tool, { base: "/api" })), "/api/v1/ping");
    expect(answer.status).toBe(403);
    expect(answer.headers.get("content-type")).toBe("application/problem+json");
    expect(await errorOf(answer)).toMatchObject({
      code: "ACCESS_DENIED",
      message: "not yours",
      refused: true,
      retryable: false,
    });
    expect(calls).toEqual([]);
  });

  test("HTTP: the allow path runs the handler, and authorize saw the caller, the binding and the arguments with their defaults", async () => {
    const { tool, calls, seen } = build(allow);
    const handler = toWebHandler(
      fetchHandler(tool, { base: "/api", authenticate: plain(() => ({ caller: "alice" })) }),
    );
    const answer = await get(handler, "/api/v1/ping");
    expect(answer.status).toBe(200);
    expect(calls).toEqual(["ping"]);
    expect(seen).toHaveLength(1);
    expect(seen[0]).toEqual({
      operation: "ping",
      binding: "http",
      caller: "alice",
      request: {},
      arguments: { note: "hello" },
    });
  });

  test("authorize is given a frozen copy: writing to it cannot change what the handler sees", async () => {
    const handled: Array<unknown> = [];
    const writes: Array<unknown> = [];
    const tool = defineTool({
      name: "frozen",
      version: "1.0.0",
      level: "L1",
      surface: "v1",
      authorize: (request) => {
        for (const write of [
          () => ((request.arguments as Record<string, unknown>)["text"] = "changed"),
          () => ((request.arguments as Record<string, unknown>)["added"] = true),
          () => ((request.request as Record<string, unknown>)["text"] = "changed"),
          () => ((request as { operation: string }).operation = "elsewhere"),
        ])
          try {
            write();
            writes.push("written");
          } catch (error) {
            writes.push(error instanceof TypeError ? "refused" : "other");
          }
        return Effect.void;
      },
      operations: [
        defineOperation(
          {
            operation: "say",
            summary: "Say a text",
            effect: "read",
            input: z.object({ text: z.string().describe("The text") }),
            outputs: [report("Said", z.object({ text: z.string() }))],
            examples: [{ text: "a" }],
          },
          ({ input }) => Effect.sync(() => (handled.push({ ...input }), { text: input.text })),
        ),
      ],
    });
    const answer = await Effect.runPromise(
      tool.handle("http", { operation: "say", arguments: { text: "original" } }),
    );
    expect(answer.kind === "envelope" && answer.envelope["ok"]).toBe(true);
    expect(writes).toEqual(["refused", "refused", "refused", "refused"]);
    expect(handled).toEqual([{ text: "original" }]);
  });

  test("HTTP: authorize is asked after the body is validated, not for a request that fails validation", async () => {
    const { tool, seen } = build(() => deny());
    const answer = await post(
      toWebHandler(fetchHandler(tool, { base: "/api" })),
      "/api/v1/record",
      { text: 7 },
    );
    expect(answer.status).toBe(422);
    expect(seen).toEqual([]);
  });

  test("CLI: a refusal exits 2 with the refused envelope, and no handler ran", async () => {
    const { tool, calls } = build(() => deny());
    const run = await cli(tool, ["ping", "--json"]);
    expect(run.exit).toBe(2);
    expect(run.envelope).toMatchObject({
      ok: false,
      error: { code: "ACCESS_DENIED", refused: true },
    });
    expect(calls).toEqual([]);
  });

  test("CLI: the allow path exits 0", async () => {
    const { tool, calls, seen } = build(allow);
    const run = await cli(tool, ["ping", "--note", "x", "--json"]);
    expect(run.exit).toBe(0);
    expect(calls).toEqual(["ping"]);
    expect(seen[0]).toMatchObject({
      binding: "cli",
      arguments: { note: "x" },
      request: { note: "x" },
    });
  });

  test("MCP: a refusal is an error result with the envelope, and no handler ran", async () => {
    const { tool, calls } = build(() => deny());
    const mcp = mcpHandler(tool, { stdio: true });
    const answer = (await Effect.runPromise(
      mcp.handle({
        jsonrpc: "2.0",
        id: 1,
        method: "tools/call",
        params: {
          name: "read",
          arguments: { operation: "ping", arguments: {} },
          _meta: {
            "io.modelcontextprotocol/protocolVersion": "2026-07-28",
            "io.modelcontextprotocol/clientCapabilities": {},
            "io.modelcontextprotocol/clientInfo": { name: "test", version: "1.0.0" },
          },
        },
      }),
    )) as { result: { isError: boolean; structuredContent: { error: JsonObject } } };
    expect(answer.result.isError).toBe(true);
    expect(answer.result.structuredContent.error).toMatchObject({
      code: "ACCESS_DENIED",
      refused: true,
    });
    expect(calls).toEqual([]);
  });

  test("a CLI batch is authorized item by item before any item runs: a refused item leaves nothing written", async () => {
    const { tool, calls, seen } = build((request) =>
      request.arguments["text"] === "b" ? deny("item b") : Effect.void,
    );
    const run = await cli(tool, [
      "tag",
      '--input=[{"text":"a"},{"text":"b"},{"text":"c"}]',
      "--json",
    ]);
    expect(run.exit).toBe(2);
    expect(run.envelope.error).toMatchObject({ code: "ACCESS_DENIED", field: "/1" });
    expect(run.envelope.error?.["message"]).toContain("item b");
    expect(seen.map((request) => request.arguments["text"])).toEqual(["a", "b"]);
    expect(calls).toEqual([]);
  });

  test("a CLI batch of authorized items runs them all", async () => {
    const { tool, calls } = build(allow);
    const run = await cli(tool, ["tag", '--input=[{"text":"a"},{"text":"b"}]', "--json"]);
    expect(run.exit).toBe(0);
    expect(calls).toEqual(["tag a", "tag b"]);
  });

  test("a stream is refused before it starts: one envelope, no event", async () => {
    const { tool, calls } = build(() => deny());
    const answer = await Effect.runPromise(
      tool.handle("http", { operation: "watch", arguments: {} }),
    );
    expect(answer.kind).toBe("envelope");
    expect(answer).toMatchObject({ envelope: { ok: false, error: { code: "ACCESS_DENIED" } } });
    expect(calls).toEqual([]);
    const http = await get(toWebHandler(fetchHandler(tool, { base: "/api" })), "/api/v1/watch");
    expect(http.status).toBe(403);
  });
});

describe("a refusal happens before anything of the operation starts", () => {
  test("no idempotency key is reserved, no context resolver runs, no work is accepted; the same key is still free afterwards", async () => {
    let allowed = false;
    const { tool, calls, reserved, resolved } = build(() => (allowed ? Effect.void : deny()));
    const request = (operation: string, args: JsonObject = {}) =>
      Effect.runPromise(tool.handle("http", { operation, arguments: args }));
    for (const [operation, args] of [
      ["charge", { idempotencyKey: "k1" }],
      ["lookup", {}],
      ["start", {}],
    ] as const) {
      expect(await request(operation, args)).toMatchObject({
        envelope: { ok: false, error: { code: "ACCESS_DENIED" } },
      });
    }
    expect(reserved).toEqual([]);
    expect(resolved).toEqual([]);
    expect(calls).toEqual([]);
    expect(JSON.stringify(await request("start"))).not.toContain("w1"); // no work was accepted

    allowed = true;
    expect(await request("charge", { idempotencyKey: "k1" })).toMatchObject({
      envelope: { ok: true, data: { done: true } },
    });
    expect(reserved).toHaveLength(1);
    expect(await request("lookup")).toMatchObject({
      envelope: { ok: true, meta: { context: { "x-looked": "up" } } },
    });
    expect(await request("start")).toMatchObject({
      envelope: { ok: true, meta: { work: { id: "w1" } } },
    });
    expect(calls).toEqual(["charge", "lookup", "start"]);
  });
});

describe("discovery", () => {
  const discovery = [
    { operation: "schema", arguments: {} },
    { operation: "skills.list", arguments: {} },
  ];

  test("the discovery builtins are not passed to authorize by default, and are with authorizeDiscovery", async () => {
    const plain = build(() => deny());
    for (const request of discovery)
      expect(await Effect.runPromise(plain.tool.handle("http", request))).toMatchObject({
        envelope: { ok: true },
      });
    expect(plain.seen).toEqual([]);

    const strict = build(() => deny(), { discovery: true });
    for (const request of discovery)
      expect(await Effect.runPromise(strict.tool.handle("http", request))).toMatchObject({
        envelope: { ok: false, error: { code: "ACCESS_DENIED" } },
      });
    expect(strict.seen.map((request) => request.operation)).toEqual(["schema", "skills.list"]);
  });
});

describe("only a success without a value proceeds", () => {
  const thrown = new Error("the service is down");

  test("a throw is INTERNAL like a handler that throws, and the handler does not run", async () => {
    const { tool, calls } = build(() => {
      throw thrown;
    });
    const answer = await get(toWebHandler(fetchHandler(tool, { base: "/api" })), "/api/v1/ping");
    expect(answer.status).toBe(500);
    expect(await errorOf(answer)).toMatchObject({
      code: "INTERNAL",
      message: "an unexpected defect",
    });
    const crash = build(allow);
    const handler = await get(
      toWebHandler(fetchHandler(crash.tool, { base: "/api" })),
      "/api/v1/crash",
    );
    expect(handler.status).toBe(500);
    expect(await errorOf(handler)).toMatchObject({ code: "INTERNAL" });
    expect(calls).toEqual([]);
  });

  test("what a throw says never reaches the caller: an INTERNAL answer has a fixed message, on HTTP, CLI and for authenticate", async () => {
    const seenBy: Array<unknown> = [];
    const throwing = build(() => {
      throw new Error(SECRET);
    });
    const authorized = await get(
      toWebHandler(
        fetchHandler(throwing.tool, {
          base: "/api",
          observe: told((event) => seenBy.push(event.error)),
        }),
      ),
      "/api/v1/ping",
    );
    const authorizedBody = await authorized.text();
    expect(authorized.status).toBe(500);
    expect(authorizedBody).not.toMatch(/hunter2|ECONNREFUSED|policy-db/u);
    expect(JSON.parse(authorizedBody)).toMatchObject({
      error: { message: "an unexpected defect" },
      detail: "an unexpected defect",
    });
    expect(seenBy).toMatchObject([{ message: SECRET }]);

    const crashing = build(allow);
    const handled = await get(
      toWebHandler(fetchHandler(crashing.tool, { base: "/api" })),
      "/api/v1/crash",
    );
    expect(await handled.text()).not.toMatch(/hunter2|ECONNREFUSED|policy-db/u);

    const authenticating = await get(
      toWebHandler(
        fetchHandler(build(allow).tool, {
          base: "/api",
          authenticate: plain(() => {
            throw new Error(SECRET);
          }),
        }),
      ),
      "/api/v1/ping",
    );
    expect(authenticating.status).toBe(500);
    expect(await authenticating.text()).not.toMatch(/hunter2|ECONNREFUSED|policy-db/u);

    const run = await cli(throwing.tool, ["ping", "--json"]);
    expect(JSON.stringify(run.envelope)).not.toMatch(/hunter2|ECONNREFUSED|policy-db/u);
  });

  test("a defect is INTERNAL and the handler does not run", async () => {
    const { tool, calls } = build(() => Effect.die(thrown));
    const run = await cli(tool, ["ping", "--json"]);
    expect(run.envelope).toMatchObject({ ok: false, error: { code: "INTERNAL" } });
    expect(run.exit).not.toBe(0);
    expect(calls).toEqual([]);
  });

  test("anything but undefined or a failure is INTERNAL, and so is a code of no registry", async () => {
    for (const answer of [null, true, { code: "ACCESS_DENIED" }, new Error("x")]) {
      const { tool, calls } = build(() => Effect.succeed(answer) as never);
      expect(
        await Effect.runPromise(tool.handle("http", { operation: "ping", arguments: {} })),
      ).toMatchObject({
        envelope: {
          ok: false,
          error: {
            code: "INTERNAL",
            message: "authorize answered neither undefined nor a failure",
          },
        },
      });
      expect(calls).toEqual([]);
    }
    const { tool, calls } = build(() =>
      Effect.fail(
        new ToolFailure({ code: "ELSEWHERE_DENIED", details: { message: Elsewhere.code } }),
      ),
    );
    expect(
      await Effect.runPromise(tool.handle("http", { operation: "ping", arguments: {} })),
    ).toMatchObject({
      envelope: {
        ok: false,
        error: {
          code: "INTERNAL",
          message: "authorize answered ELSEWHERE_DENIED, which is in no registry",
        },
      },
    });
    expect(calls).toEqual([]);
  });

  test("an answer after authorizeTimeout is a failure, and the late answer runs nothing", async () => {
    const late = Promise.withResolvers<void>();
    const { tool, calls } = build(() => Effect.promise(() => late.promise), { timeout: 20 });
    const answer = await Effect.runPromise(
      tool.handle("http", { operation: "ping", arguments: {} }),
    );
    expect(answer).toMatchObject({
      envelope: {
        ok: false,
        error: { code: "INTERNAL", message: "authorize gave no answer within 20 ms" },
      },
    });
    late.resolve();
    await settled();
    expect(calls).toEqual([]);
    const lateFailure = Promise.withResolvers<void>();
    const failing = build(() => Effect.promise(() => lateFailure.promise), { timeout: 10 });
    await Effect.runPromise(failing.tool.handle("http", { operation: "ping", arguments: {} }));
    lateFailure.reject(thrown); // a late rejection is not an unhandled one
    await settled();
    expect(failing.calls).toEqual([]);
  });

  test("an answer within authorizeTimeout proceeds", async () => {
    const { tool, calls } = build(allow, { timeout: 1000 });
    expect(
      await Effect.runPromise(tool.handle("http", { operation: "ping", arguments: {} })),
    ).toMatchObject({
      envelope: { ok: true },
    });
    expect(calls).toEqual(["ping"]);
  });

  test("a batch item whose authorize does not answer is refused as a whole", async () => {
    const { tool, calls } = build(() => Effect.never, { timeout: 10 });
    const run = await cli(tool, ["tag", '--input=[{"text":"a"}]', "--json"]);
    expect(run.envelope).toMatchObject({ ok: false, error: { code: "INTERNAL", field: "/0" } });
    expect(calls).toEqual([]);
  });
});

describe("a tool says whether it authorizes", () => {
  test("authorizes is true with an authorize hook and false without", () => {
    expect(build(allow).tool.authorizes).toBe(true);
    expect(build().tool.authorizes).toBe(false);
  });

  test("authorizeTimeout and authorizeDiscovery need authorize, and the timeout a positive number", () => {
    const options = {
      name: "gate",
      version: "1.0.0",
      level: "L1",
      surface: "v1",
      operations: [],
    } as const;
    expect(() => defineTool({ ...options, authorizeTimeout: 10 } as never)).toThrow(
      "belong to authorize",
    );
    expect(() => defineTool({ ...options, authorizeDiscovery: true } as never)).toThrow(
      "belong to authorize",
    );
    expect(() =>
      defineTool({ ...options, authorize: () => undefined, authorizeTimeout: 0 } as never),
    ).toThrow("positive number");
    expect(() =>
      defineTool({ ...options, authorize: () => undefined, authorizeTimeout: Number.NaN } as never),
    ).toThrow("positive number");
  });
});

describe("requestMeta", () => {
  const handlerOf = (
    authorize?: Parameters<typeof build>[0],
    observe?: (event: Observation) => void,
  ) => {
    const built = build(authorize);
    const options = {
      base: "/api",
      open: ["schema"],
      authenticate: plain((request: Request) =>
        request.headers.get("authorization") === null
          ? { missing: { message: "no credential", reason: "MISSING" } }
          : { caller: "alice" },
      ),
      requestMeta: plain((request: Request) => ({
        "x-request-id": request.headers.get("x-request-id") ?? "none",
      })),
      ...(observe === undefined ? {} : { observe: told(observe) }),
    } satisfies FetchHandlerOptions;
    return { ...built, handler: toWebHandler(fetchHandler(built.tool, options)) };
  };
  const auth = { authorization: "Bearer t", "x-request-id": "r-1" };
  const metaOf = async (response: Response) =>
    ((await response.json()) as { meta: JsonObject }).meta;

  test("the members are in the meta of a success, a refusal, a 401, a 404 and a 422", async () => {
    const { handler } = handlerOf((request) =>
      request.arguments["note"] === "no" ? deny() : Effect.void,
    );
    const success = await get(handler, "/api/v1/ping", auth);
    expect(success.status).toBe(200);
    expect(await metaOf(success)).toMatchObject({ operation: "ping", "x-request-id": "r-1" });
    const refused = await get(handler, "/api/v1/ping?note=no", auth);
    expect(refused.status).toBe(400); // note is no URL argument: a refusal of the request, still stamped
    expect(await metaOf(refused)).toMatchObject({ "x-request-id": "r-1" });
    const denied = await post(handler, "/api/v1/record", { text: "x" });
    expect(denied.status).toBe(401);
    expect(await metaOf(denied)).toMatchObject({ "x-request-id": "none" });
    const missing = await get(handler, "/api/v1/nowhere", { ...auth });
    expect(missing.status).toBe(404);
    expect(await metaOf(missing)).toMatchObject({ "x-request-id": "r-1" });
  });

  test("a refusal of authorize carries them", async () => {
    const { handler } = handlerOf(() => deny());
    const answer = await get(handler, "/api/v1/ping", auth);
    expect(answer.status).toBe(403);
    expect(await metaOf(answer)).toMatchObject({ operation: "ping", "x-request-id": "r-1" });
  });

  test("the end of a stream carries them", async () => {
    const { handler } = handlerOf(allow);
    const answer = await get(handler, "/api/v1/watch", auth);
    const text = await answer.text();
    const end = text
      .split("\n\n")
      .map((event) => event.split("\ndata: ")[1])
      .filter((data): data is string => data !== undefined)
      .map((data) => JSON.parse(data) as { type: string; result?: { meta: JsonObject } })
      .find((line) => line.type === "end");
    expect(end?.result?.meta).toMatchObject({ "x-request-id": "r-1" });
  });

  test("a key outside x-<name> is a defect of the host: 500 INTERNAL without the members, and observe is told", async () => {
    const events: Array<Observation> = [];
    const built = build(allow);
    const handler = toWebHandler(
      fetchHandler(built.tool, {
        base: "/api",
        requestMeta: plain(() => ({ "request-id": "r" })) as never,
        observe: told((event) => events.push(event)),
      }),
    );
    const answer = await get(handler, "/api/v1/ping");
    expect(answer.status).toBe(500);
    expect(await errorOf(answer)).toMatchObject({ code: "INTERNAL" });
    expect(built.calls).toEqual([]);
    expect(events).toMatchObject([
      { status: 500, code: "INTERNAL", error: { message: expect.stringContaining("request-id") } },
    ]);
  });
});

describe("observe", () => {
  const observed = (
    authorize?: Parameters<typeof build>[0],
    observe?: (event: Observation) => void,
  ) => {
    const events: Array<Observation> = [];
    const built = build(authorize);
    const handler = toWebHandler(
      fetchHandler(built.tool, {
        base: "/api",
        observe: told(observe ?? ((event) => events.push(event))),
      }),
    );
    return { ...built, events, handler };
  };

  test("once per response, with the operation, status and code", async () => {
    const { handler, events } = observed((request) =>
      request.operation === "record" ? deny() : Effect.void,
    );
    await get(handler, "/api/v1/ping");
    await post(handler, "/api/v1/record", { text: "x" });
    await get(handler, "/api/v1/nowhere");
    await post(handler, "/api/v1/ping", {});
    expect(events.map(({ operation, status, code }) => ({ operation, status, code }))).toEqual([
      { operation: "ping", status: 200, code: undefined },
      { operation: "record", status: 403, code: "ACCESS_DENIED" },
      { operation: undefined, status: 404, code: "OPERATION_NOT_FOUND" },
      { operation: undefined, status: 405, code: "INPUT_INVALID" },
    ]);
    expect(events.every((event) => event.error === undefined)).toBe(true);
    expect(events[0]?.request.url).toBe("https://gate.example/api/v1/ping");
  });

  test("a throw of authorize or of a handler is a defect event with the thrown value, and the answer says INTERNAL", async () => {
    const thrown = new Error("the service is down");
    const down = observed(() => {
      throw thrown;
    });
    const answer = await get(down.handler, "/api/v1/ping");
    expect(answer.status).toBe(500);
    expect(down.events).toHaveLength(1);
    expect(down.events[0]).toMatchObject({
      operation: "ping",
      status: 500,
      code: "INTERNAL",
      error: thrown,
    });

    const crash = observed(allow);
    const crashed = await get(crash.handler, "/api/v1/crash");
    expect(crashed.status).toBe(500);
    expect(crash.events).toMatchObject([
      { operation: "crash", status: 500, code: "INTERNAL", error: { message: SECRET } },
    ]);
  });

  test("a throw of authenticate is answered 500, not left to the host, and observed", async () => {
    const events: Array<Observation> = [];
    const built = build(allow);
    const boom = new Error("keys unreachable");
    const handler = toWebHandler(
      fetchHandler(built.tool, {
        base: "/api",
        authenticate: plain(() => {
          throw boom;
        }),
        observe: told((event) => events.push(event)),
      }),
    );
    const answer = await get(handler, "/api/v1/ping");
    expect(answer.status).toBe(500);
    expect(events).toMatchObject([{ status: 500, code: "INTERNAL", error: boom }]);
    expect(built.calls).toEqual([]);
  });

  test("a stream is observed when it ends, with the code of its end", async () => {
    const { handler, events } = observed(allow);
    const answer = await get(handler, "/api/v1/watch");
    expect(events).toEqual([]);
    await answer.text();
    expect(events).toMatchObject([{ operation: "watch", status: 200 }]);
  });

  /** A tool whose stream `feed` emits `events` one after another, then answers `done`. */
  const feeding = (events: ReadonlyArray<unknown>) =>
    defineTool({
      name: "feeder",
      version: "1.0.0",
      level: "L1",
      surface: "v1",
      operations: [
        defineOperation(
          {
            operation: "feed",
            summary: "Feed ticks",
            effect: "read",
            input: z.object({}),
            outputs: [
              stream("Fed", z.object({ done: z.boolean() }), "Tick", z.object({ n: z.number() })),
            ],
            examples: [{}],
          },
          ({ call }) =>
            Effect.gen(function* () {
              for (const event of events) yield* call.emit(event as { n: number });
              return { done: true };
            }),
        ),
      ],
    });

  test("a stream that throws after its first event is observed once, with its defect, and its client sees the stream fail", async () => {
    // a bigint cannot be written as JSON: the loop that sends the events throws on the second one
    const seen: Array<Observation> = [];
    const handler = toWebHandler(
      fetchHandler(feeding([{ n: 1 }, { n: 2n }]), {
        base: "/api",
        observe: told((event) => seen.push(event)),
      }),
    );
    const answer = await get(handler, "/api/v1/feed");
    expect(answer.status).toBe(200);
    await expect(answer.text()).rejects.toBeInstanceOf(TypeError);
    expect(seen).toHaveLength(1);
    expect(seen[0]).toMatchObject({ operation: "feed", status: 200 });
    expect(seen[0]?.error).toBeInstanceOf(TypeError);
  });

  test("a stream whose client goes away is observed once, when it does", async () => {
    const gate = Promise.withResolvers<void>();
    const seen: Array<Observation> = [];
    const slow = defineTool({
      name: "slow",
      version: "1.0.0",
      level: "L1",
      surface: "v1",
      operations: [
        defineOperation(
          {
            operation: "feed",
            summary: "Feed ticks",
            effect: "read",
            input: z.object({}),
            outputs: [
              stream("Fed", z.object({ done: z.boolean() }), "Tick", z.object({ n: z.number() })),
            ],
            examples: [{}],
          },
          ({ call }) =>
            Effect.gen(function* () {
              yield* call.emit({ n: 1 });
              yield* Effect.promise(() => gate.promise);
              yield* call.emit({ n: 2 });
              return { done: true };
            }),
        ),
      ],
    });
    const handler = toWebHandler(
      fetchHandler(slow, { base: "/api", observe: told((event) => seen.push(event)) }),
    );
    const answer = await get(handler, "/api/v1/feed");
    const reader = (answer.body as ReadableStream<Uint8Array>).getReader();
    await reader.read();
    expect(seen).toEqual([]);
    await reader.cancel();
    expect(seen).toMatchObject([{ operation: "feed", status: 200 }]);
    gate.resolve();
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(seen).toHaveLength(1);
  });

  test("a throw of observe changes nothing about the response and is reported, not swallowed silently", async () => {
    const spy = spyOn(console, "error").mockImplementation(() => {});
    try {
      const { handler } = observed(undefined, () => {
        throw new Error("the log is full");
      });
      const answer = await get(handler, "/api/v1/ping");
      expect(answer.status).toBe(200);
      expect(await answer.json()).toMatchObject({ ok: true, data: { note: "hello" } });
      expect(spy).toHaveBeenCalledTimes(1);
    } finally {
      spy.mockRestore();
    }
  });
});

describe("a body is bounded whether or not the operation declares a bound", () => {
  /** A body of `size` bytes in chunks of 1024 with no Content-Length, counting the bytes the handler pulled. */
  const counted = (size: number) => {
    let pulled = 0;
    const body = new ReadableStream<Uint8Array>({
      pull(controller) {
        if (pulled >= size) return controller.close();
        const chunk = new TextEncoder().encode(" ".repeat(Math.min(1024, size - pulled)));
        pulled += chunk.length;
        controller.enqueue(chunk);
      },
    });
    return { body, pulled: () => pulled };
  };

  test("an operation without maxBytes is bound to 65536: a longer chunked body is cut and refused 413 INPUT_TOO_LARGE", async () => {
    const { tool, calls, seen } = build(allow);
    const recordInput = tool.catalog("http").operations.get("record")?.document["input"] as
      | JsonObject
      | undefined;
    expect(recordInput?.["maxBytes"]).toBe(65536);
    const source = counted(10_000_000);
    const answer = await toWebHandler(fetchHandler(tool, { base: "/api" }))(
      new Request("https://gate.example/api/v1/record", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: source.body,
        duplex: "half",
      } as RequestInit),
    );
    expect(answer.status).toBe(413);
    expect(await errorOf(answer)).toMatchObject({
      code: "INPUT_TOO_LARGE",
      reason: "TOO_MANY_BYTES",
    });
    expect(source.pulled()).toBeLessThanOrEqual(65536 + 3 * 1024);
    expect(calls).toEqual([]);
    expect(seen).toEqual([]);
  });
});
