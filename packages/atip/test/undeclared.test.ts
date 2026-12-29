/**
 * Undeclared failures: an operation's code answers only the codes its CLI catalog lists or implies (ATIP-0022 5.2). Every
 * other code, and a returned `INTERNAL`, is answered `INTERNAL` with nothing of the failure, logged once, and keyed as a
 * throw is (ATIP-0043 1 step 5).
 */
import { afterEach, beforeEach, describe, expect, type Mock, spyOn, test } from "bun:test";
import { Effect } from "effect";
import { z } from "zod";
import {
  answer,
  type CliIo,
  CoreErrors,
  defineCollection,
  defineError,
  defineOperation,
  defineTool,
  fetchHandler,
  toWebHandler,
  type FetchHandlerOptions,
  type JsonObject,
  mcpHandler,
  memoryIdempotencyStore,
  type Observation,
  type Reconciled,
  report,
  runCli,
  stream,
  type Tool,
  ToolFailure,
  UndeclaredFailure,
} from "../src/index.ts";
import { reserved } from "../src/zod.ts";
import { plain, told } from "./support.ts";

const Listed = defineError({ code: "JOB_FAILED", meaning: "The job failed", fix: "Read the log" });
const Busy = defineError({
  code: "QUEUE_UNAVAILABLE",
  meaning: "The queue is busy",
  fix: "Repeat later",
});
const Malformed = defineError({
  code: "NOTE_INVALID",
  meaning: "The note is not one",
  fix: "Change the note",
});
const Elsewhere = defineError({
  code: "ELSEWHERE_DENIED",
  meaning: "Another operation's code",
  fix: "Ask for access",
});
const Unreconciled = defineError({
  code: "JOB_RECONCILIATION_REQUIRED",
  meaning: "Nothing says whether the first request started the job",
  fix: "See the job list",
});

/** Text no answer and no log line may hold. */
const SECRET = "token-4f2a";

/** A failure of `code` whose every member holds `SECRET`, as a lower layer's would. */
const failing = (code: string): Effect.Effect<never, never> =>
  Effect.fail(
    new ToolFailure({
      code,
      details: {
        message: SECRET,
        reason: SECRET,
        field: `/${SECRET}`,
        hint: { text: SECRET },
        expected: [SECRET],
        received: SECRET,
        data: { secret: SECRET },
        warnings: [{ code: "SECRET_SEEN", message: SECRET }],
        next: [{ operation: "other", arguments: { secret: SECRET } }],
        retryAfter: 7,
      },
    }),
  ) as never;

type Stage = "handler" | "context" | "plan" | "commit";

/**
 * The operations `run` (read, with a validator, a cursor and a batch), `write` (keyed, replay-safe), `prune` (keyed,
 * destructive) and `other`, which lists `ELSEWHERE_DENIED`. The piece of code `at` answers `outcome()`; `entered` counts
 * the runs of the pieces that make an effect.
 */
const jobs = (at: Stage, outcome: () => Effect.Effect<never, never> | undefined) => {
  const entered = { count: 0 };
  const piece = <A>(stage: Stage, value: A) =>
    Effect.suspend(() => (at === stage ? outcome() : undefined) ?? Effect.succeed(value));
  const effectful = <A>(stage: Stage, value: A) =>
    Effect.suspend(() => {
      entered.count += 1;
      return piece(stage, value);
    });
  const context = () => piece("context", { region: "eu" });
  const tool = defineTool({
    name: "jobs",
    version: "1.0.0",
    level: "L1",
    surface: "v1",
    idempotency: memoryIdempotencyStore(),
    errors: [Unreconciled],
    operations: [
      defineOperation(
        {
          operation: "run",
          summary: "Run a job",
          effect: "read",
          input: z.object({
            cursor: reserved.cursor,
            note: z.string().optional().describe("A note"),
          }),
          errors: [Listed],
          validators: [
            {
              arguments: ["note"],
              error: Malformed,
              description: "a note is not x",
              rejects: [{ note: "x" }],
              check: (args) => (args.note === "x" ? { message: "no x" } : undefined),
            },
          ],
          batch: { name: "Batch", schema: z.object({ items: z.array(z.unknown()) }), maxItems: 3 },
          outputs: [report("Ran", z.object({ n: z.int() }))],
          examples: [{}],
          context,
        },
        () => effectful("handler", { n: 1 }),
      ),
      defineOperation(
        {
          operation: "write",
          summary: "Write a job",
          effect: "write",
          idempotency: "replay-safe",
          input: z.object({ idempotencyKey: reserved.idempotencyKey }),
          errors: [Busy, Listed],
          outputs: [report("Written", z.object({ n: z.int() }))],
          examples: [{}],
          context,
        },
        () => effectful("handler", { n: 1 }),
      ),
      defineOperation(
        {
          operation: "prune",
          summary: "Prune the jobs",
          effect: "destructive",
          idempotency: "replay-safe",
          input: z.object({
            commit: reserved.commit,
            planDigest: reserved.planDigest,
            idempotencyKey: reserved.idempotencyKey,
          }),
          outputs: [report("Pruned", z.object({ committed: z.boolean() }))],
          examples: [{}],
          context,
        },
        {
          plan: () => piece("plan", { data: {}, effects: [], digest: `sha256:${"0".repeat(64)}` }),
          commit: () => effectful("commit", {}),
        },
      ),
      defineOperation(
        {
          operation: "other",
          summary: "Another operation",
          effect: "read",
          input: z.object({}),
          errors: [Elsewhere],
          outputs: [report("Other", z.object({}))],
          examples: [{}],
        },
        () => Effect.succeed({}),
      ),
    ],
  });
  return { tool, entered };
};

const COMMIT = { commit: true, planDigest: `sha256:${"0".repeat(64)}`, idempotencyKey: "k1" };
const STAGES: ReadonlyArray<readonly [Stage, string, JsonObject]> = [
  ["handler", "run", {}],
  ["context", "run", {}],
  ["plan", "prune", { idempotencyKey: "k1" }],
  ["commit", "prune", COMMIT],
];

/** The envelope of one request on `handle`, with what its defect hook received. */
const call = async (tool: Tool, operation: string, args: JsonObject) => {
  const reports: Array<unknown> = [];
  const answered = await Effect.runPromise(
    tool.handle(
      "http",
      { operation, arguments: args },
      { defect: told((error) => reports.push(error)) },
    ),
  );
  if (answered.kind !== "envelope") throw new Error("a stream was not expected");
  const envelope = answered.envelope;
  return {
    envelope,
    error: envelope["error"] as JsonObject | undefined,
    reports: reports as Array<UndeclaredFailure>,
  };
};

const io = (): CliIo & { out: string; err: string } => {
  const kept = {
    out: "",
    err: "",
    env: {},
    stdinIsTty: true,
    readStdin: Effect.sync(() => new Uint8Array()),
    readFile: () => Effect.succeed(new Uint8Array()),
    stdout: told((chunk: string | Uint8Array) => void (kept.out += String(chunk))),
    stderr: told((chunk: string) => void (kept.err += chunk)),
  };
  return kept;
};

const post = (path: string, body: JsonObject, headers: Record<string, string> = {}) =>
  new Request(`https://jobs.example/v1/${path}`, {
    method: "POST",
    headers: { "content-type": "application/json", ...headers },
    body: JSON.stringify(body),
  });

const get = (path: string) => new Request(`https://jobs.example/v1/${path}`);

const mcpMeta = {
  "io.modelcontextprotocol/protocolVersion": "2026-07-28",
  "io.modelcontextprotocol/clientCapabilities": {
    extensions: { "io.modelcontextprotocol/tasks": {} },
  },
};

let logged: Mock<typeof console.error>;
beforeEach(() => {
  logged = spyOn(console, "error").mockImplementation(() => {});
});
afterEach(() => logged.mockRestore());

/** What reached `console.error`, one string a call. */
const lines = () => logged.mock.calls.map((args) => args.map(String).join(" "));

const DEFECT = {
  code: "INTERNAL",
  message: "an unexpected defect",
  retryable: false,
  refused: false,
};

describe("which codes an operation answers (F1)", () => {
  test("a listed code, a validator's and an implied CURSOR_INVALID are answered", async () => {
    for (const code of ["JOB_FAILED", "NOTE_INVALID", "CURSOR_INVALID"]) {
      const { tool } = jobs("handler", () => failing(code));
      const run = await call(tool, "run", {});
      expect(run.error).toMatchObject({ code, message: SECRET });
      expect(run.reports).toEqual([]);
    }
    expect(lines()).toEqual([]);
  });

  test("BATCH_INCOMPLETE of a batch operation is answered on HTTP as on the CLI", async () => {
    const { tool } = jobs("handler", () => failing("BATCH_INCOMPLETE"));
    const http = await toWebHandler(fetchHandler(tool))(get("run"));
    const cli = io();
    await Effect.runPromise(runCli(tool, ["run", "--json"], cli));
    expect(((await http.json()) as JsonObject)["error"]).toMatchObject({
      code: "BATCH_INCOMPLETE",
    });
    expect((JSON.parse(cli.out) as JsonObject)["error"]).toMatchObject({
      code: "BATCH_INCOMPLETE",
    });
    expect(cli.err).toBe("");
  });

  for (const [stage, operation, args] of STAGES)
    for (const [kind, code] of [
      ["another operation's code", "ELSEWHERE_DENIED"],
      ["an unlisted core code", "UNVERIFIABLE"],
      ["a code in no registry", "NOWHERE_DENIED"],
    ] as const)
      test(`${kind} from ${stage} is INTERNAL with nothing of the failure`, async () => {
        const { tool } = jobs(stage, () => failing(code));
        const run = await call(tool, operation, args);
        expect(run.error).toEqual(DEFECT);
        expect(JSON.stringify(run.envelope)).not.toContain(SECRET);
        expect(run.envelope["data"]).toBeUndefined();
        expect(run.reports.map((report) => report.code)).toEqual([code]);
      });

  test("PLAN_STALE is undeclared without commit, and CURSOR_INVALID without cursor", async () => {
    for (const code of ["PLAN_STALE", "CURSOR_INVALID"]) {
      const { tool } = jobs("handler", () => failing(code));
      expect((await call(tool, "write", { idempotencyKey: "k1" })).error).toEqual(DEFECT);
    }
  });

  test("meta.context stays on the answer of an undeclared failure", async () => {
    const { tool } = jobs("handler", () => failing("ELSEWHERE_DENIED"));
    const run = await call(tool, "run", {});
    expect((run.envelope["meta"] as JsonObject)["context"]).toEqual({ region: "eu" });
  });

  test("a core code is answered only when listed, and a listed INTERNAL keeps nothing but its code", async () => {
    type Core = typeof CoreErrors.UNVERIFIABLE | typeof CoreErrors.INTERNAL;
    const answered = async (error: Core, errors: ReadonlyArray<Core>) => {
      const tool = defineTool({
        name: "gate",
        version: "1.0.0",
        level: "L1",
        surface: "v1",
        operations: [
          defineOperation(
            {
              operation: "check",
              summary: "Check",
              effect: "read",
              input: z.object({}),
              errors,
              outputs: [report("Checked", z.object({}))],
              examples: [{}],
            },
            () => error.fail({ message: "nothing to check" }),
          ),
        ],
      });
      return (await call(tool, "check", {})).error;
    };
    const { UNVERIFIABLE, INTERNAL } = CoreErrors;
    expect(await answered(UNVERIFIABLE, [UNVERIFIABLE])).toMatchObject({
      code: "UNVERIFIABLE",
      message: "nothing to check",
    });
    expect(await answered(UNVERIFIABLE, [])).toEqual(DEFECT);
    expect(await answered(INTERNAL, [INTERNAL])).toEqual(DEFECT);
  });
});

describe("the answer and the log (F2)", () => {
  test("the defect hook receives operation, code and cause once, and nothing is written", async () => {
    const failure = new ToolFailure({ code: "ELSEWHERE_DENIED", details: { message: SECRET } });
    const { tool } = jobs("handler", () => Effect.fail(failure) as never);
    const run = await call(tool, "run", {});
    expect(run.reports).toHaveLength(1);
    const [report] = run.reports;
    expect(report).toBeInstanceOf(UndeclaredFailure);
    expect(report).toBeInstanceOf(Error);
    expect(report).toMatchObject({ operation: "run", code: "ELSEWHERE_DENIED" });
    expect(report?.cause).toBe(failure);
    expect(report?.message).toBe(
      "run failed with ELSEWHERE_DENIED, which the operation does not declare",
    );
    expect(report?.requestId).toBeUndefined();
    expect(lines()).toEqual([]);
  });

  test("observe receives it once with INTERNAL and 500, and nothing is written", async () => {
    const seen: Array<Observation> = [];
    const { tool } = jobs("handler", () => failing("ELSEWHERE_DENIED"));
    const response = await toWebHandler(
      fetchHandler(tool, { observe: told((event) => seen.push(event)) }),
    )(get("run"));
    expect(response.status).toBe(500);
    expect(seen).toMatchObject([{ operation: "run", status: 500, code: "INTERNAL" }]);
    expect(seen[0]?.error).toMatchObject({ operation: "run", code: "ELSEWHERE_DENIED" });
    expect(lines()).toEqual([]);
  });

  const LINE = "run failed with ELSEWHERE_DENIED, which the operation does not declare";

  test("without a hook, one line names both: the stderr of CliIo", async () => {
    const { tool } = jobs("handler", () => failing("ELSEWHERE_DENIED"));
    const cli = io();
    expect(await Effect.runPromise(runCli(tool, ["run", "--json"], cli))).toBe(1);
    expect(cli.err).toBe(`${LINE}\n`);
    expect(cli.out).not.toContain(SECRET);
    expect(lines()).toEqual([]);
  });

  test("without a hook, one line names both: console.error for HTTP, MCP and handle", async () => {
    const { tool } = jobs("handler", () => failing("ELSEWHERE_DENIED"));
    await toWebHandler(fetchHandler(tool))(get("run"));
    expect(lines()).toEqual([LINE]);
    logged.mockClear();
    const reply = await Effect.runPromise(
      mcpHandler(tool).handle({
        jsonrpc: "2.0",
        id: 1,
        method: "tools/call",
        params: { name: "read", arguments: { operation: "run", arguments: {} }, _meta: mcpMeta },
      }),
    );
    expect(JSON.stringify(reply)).not.toContain(SECRET);
    expect(lines()).toEqual([LINE]);
    logged.mockClear();
    await Effect.runPromise(tool.handle("http", { operation: "run" }));
    expect(lines()).toEqual([LINE]);
    logged.mockClear();
    await Effect.runPromise(tool.handleBatch("run", [{}]));
    expect(lines()).toEqual([LINE]);
  });

  test("a returned INTERNAL is answered with the fixed message and reported once", async () => {
    const { tool } = jobs("handler", () => failing("INTERNAL"));
    const run = await call(tool, "run", {});
    expect(run.error).toEqual(DEFECT);
    expect(run.reports.map((report) => [report.code, report.message])).toEqual([
      ["INTERNAL", "run returned INTERNAL"],
    ]);
  });

  test("neither the answer nor the line of a returned INTERNAL holds what the handler wrote, and no 500 is stored", async () => {
    let failures = 0;
    const { tool, entered } = jobs("handler", () =>
      failures++ === 0 ? failing("INTERNAL") : undefined,
    );
    const first = await Effect.runPromise(
      tool.handle("http", {
        operation: "write",
        arguments: { idempotencyKey: "k1" },
      }),
    );
    expect(JSON.stringify(first)).not.toContain(SECRET);
    expect(lines()).toEqual(["write returned INTERNAL"]);
    const repeat = await call(tool, "write", { idempotencyKey: "k1" });
    expect(repeat.envelope["data"]).toEqual({ n: 1 });
    expect(entered.count).toBe(2);
  });

  const withRequestId = async (id: unknown, observe: boolean) => {
    const seen: Array<Observation> = [];
    const { tool } = jobs("handler", () => failing("ELSEWHERE_DENIED"));
    const options: FetchHandlerOptions = {
      requestMeta: plain(() => (id === undefined ? {} : { "x-request-id": id as string })),
      ...(observe ? { observe: told((event) => seen.push(event)) } : {}),
    };
    await toWebHandler(fetchHandler(tool, options))(get("run"));
    return seen[0]?.error as UndeclaredFailure | undefined;
  };

  test("the x-request-id of requestMeta is in the hook's value and in the line", async () => {
    const report = await withRequestId("a.B_1:c-2", true);
    expect(report?.requestId).toBe("a.B_1:c-2");
    expect(report?.message).toBe(`${LINE} (request a.B_1:c-2)`);
    await withRequestId("r".repeat(128), false);
    expect(lines()).toEqual([`${LINE} (request ${"r".repeat(128)})`]);
  });

  test("without an x-request-id, or with one outside the grammar, there is no requestId and no request part", async () => {
    for (const id of [undefined, "", "r".repeat(129), "two words", "a\nb", 7]) {
      const report = await withRequestId(id, true);
      expect(report).toBeInstanceOf(UndeclaredFailure);
      expect(report && "requestId" in report).toBe(false);
      expect(report?.message).toBe(LINE);
    }
  });

  /** A stream that emits one event, waits for `gate`, then fails with `ELSEWHERE_DENIED`. */
  const feed = (gate: Promise<void>) =>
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
              stream("Fed", z.object({ done: z.boolean() }), "Tick", z.object({ n: z.int() })),
            ],
            examples: [{}],
          },
          ({ call }) =>
            Effect.promise(async () => {
              await Effect.runPromise(call.emit({ n: 1 }));
              await gate;
            }).pipe(Effect.andThen(failing("ELSEWHERE_DENIED"))),
        ),
      ],
    });
  const FEED_LINE = "feed failed with ELSEWHERE_DENIED, which the operation does not declare";

  test("a stream read to its end is observed with the failure, and nothing is written", async () => {
    const seen: Array<Observation> = [];
    const handler = toWebHandler(
      fetchHandler(feed(Promise.resolve()), {
        observe: told((event) => seen.push(event)),
      }),
    );
    await (await handler(get("feed"))).text();
    expect(seen).toMatchObject([{ operation: "feed", status: 200, code: "INTERNAL" }]);
    expect(seen[0]?.error).toBeInstanceOf(UndeclaredFailure);
    expect(lines()).toEqual([]);
  });

  test("a failure after the client cancelled misses observe and is written once", async () => {
    const gate = Promise.withResolvers<void>();
    const written = Promise.withResolvers<void>();
    logged.mockImplementation(() => written.resolve());
    const seen: Array<Observation> = [];
    const handler = toWebHandler(
      fetchHandler(feed(gate.promise), { observe: told((event) => seen.push(event)) }),
    );
    const response = await handler(get("feed"));
    const reader = (response.body as ReadableStream<Uint8Array>).getReader();
    await reader.read();
    await reader.cancel();
    expect(seen).toHaveLength(1);
    expect(seen[0]?.error).toBeUndefined();
    gate.resolve();
    await written.promise;
    expect(seen).toHaveLength(1);
    expect(lines()).toEqual([FEED_LINE]);
  });

  test("a hook that throws leaves one line for the failure", async () => {
    const throwing = () => {
      throw new Error("the log is full");
    };
    const { tool } = jobs("handler", () => failing("ELSEWHERE_DENIED"));
    await Effect.runPromise(tool.handle("http", { operation: "run" }, { defect: throwing }));
    expect(lines()).toEqual([LINE]);
    logged.mockClear();
    await toWebHandler(fetchHandler(tool, { observe: throwing }))(get("run"));
    expect(lines().filter((line) => line === LINE)).toHaveLength(1);
    // the report of the hook that threw stays beside the line
    expect(lines()).toHaveLength(2);
  });

  test("an observe that rethrows the failure, or wraps it, is reported without it: the raw failure is in no line", async () => {
    const rethrown = [
      (error: unknown) => error,
      (error: unknown) => new Error("the log is full", { cause: error }),
      (error: unknown) =>
        new Error("the report failed", { cause: new Error("x", { cause: error }) }),
    ];
    for (const wrap of rethrown) {
      logged.mockClear();
      const { tool } = jobs("handler", () => failing("ELSEWHERE_DENIED"));
      await toWebHandler(
        fetchHandler(tool, {
          observe: told((event) => {
            throw wrap(event.error);
          }),
        }),
      )(get("run"));
      expect(lines()).toEqual(["@monotide/atip: observe threw; the response is unchanged", LINE]);
      // as `console.error` would print each argument: an error with its `cause`
      expect(Bun.inspect(logged.mock.calls)).not.toContain(SECRET);
    }
  });

  test("a well-formed code is printed; anything else is (malformed code), on one line", async () => {
    for (const [code, printed] of [
      ["NOWHERE_DENIED", "NOWHERE_DENIED"],
      [`${"A".repeat(56)}_DENIED`, `${"A".repeat(56)}_DENIED`],
      [`${"A".repeat(57)}_DENIED`, "(malformed code)"],
      [`NOWHERE_DENIED\nforged ${SECRET}`, "(malformed code)"],
      [`upstream said: ${SECRET}`, "(malformed code)"],
      [42 as unknown as string, "(malformed code)"],
    ] as const) {
      logged.mockClear();
      const { tool } = jobs("handler", () => failing(code));
      const answered = await Effect.runPromise(tool.handle("http", { operation: "run" }));
      expect(lines()).toEqual([`run failed with ${printed}, which the operation does not declare`]);
      expect(JSON.stringify(answered)).not.toContain(SECRET);
    }
  });
});

describe("idempotency keys (F3)", () => {
  const key = { idempotencyKey: "k1" };

  test("a declared refusal releases the key, a declared FAILED settles it", async () => {
    for (const [code, runs] of [
      ["QUEUE_UNAVAILABLE", 2],
      ["JOB_FAILED", 1],
    ] as const) {
      const { tool, entered } = jobs("handler", () => failing(code));
      expect((await call(tool, "write", key)).error).toMatchObject({ code });
      expect((await call(tool, "write", key)).error).toMatchObject({ code });
      expect(entered.count).toBe(runs);
    }
  });

  test("an undeclared refusal of the plan releases the key: the repeat runs", async () => {
    let failures = 0;
    const { tool, entered } = jobs("plan", () =>
      failures++ === 0 ? failing("ELSEWHERE_DENIED") : undefined,
    );
    expect((await call(tool, "prune", COMMIT)).error).toEqual(DEFECT);
    expect((await call(tool, "prune", COMMIT)).envelope["data"]).toMatchObject({
      committed: true,
    });
    expect(entered.count).toBe(1);
  });

  /**
   * A keyed `start` and a `clean` whose first run of the handler or `commit` fails with `ELSEWHERE_DENIED`, a refusal that
   * would release a declared code's key; `reconcile` answers each repeat of the key.
   */
  const reconciled = (reconcile: () => Effect.Effect<Reconciled<never>, never>) => {
    const entered = { count: 0 };
    const asked = { count: 0 };
    const work = () =>
      Effect.suspend(() =>
        entered.count++ === 0 ? failing("ELSEWHERE_DENIED") : Effect.succeed({ n: 1 }),
      );
    const reconciliation = {
      error: Unreconciled,
      inspect: () => ({ operation: "list", arguments: {} }),
      reconcile: () =>
        Effect.suspend(() => {
          asked.count += 1;
          return reconcile();
        }),
    };
    const tool = defineTool({
      name: "jobs",
      version: "1.0.0",
      level: "L1",
      surface: "v1",
      idempotency: memoryIdempotencyStore(),
      operations: [
        defineOperation(
          {
            operation: "start",
            summary: "Start a job",
            effect: "write",
            idempotency: "appends",
            input: z.object({ idempotencyKey: reserved.idempotencyKey }),
            outputs: [report("Started", z.object({ n: z.int() }))],
            errors: [Listed, Busy],
            examples: [{}],
            reconciliation,
          },
          work,
        ),
        defineOperation(
          {
            operation: "clean",
            summary: "Clean the jobs",
            effect: "destructive",
            idempotency: "appends",
            input: z.object({
              commit: reserved.commit,
              planDigest: reserved.planDigest,
              idempotencyKey: reserved.idempotencyKey,
            }),
            outputs: [report("Cleaned", z.object({ committed: z.boolean() }))],
            examples: [{}],
            reconciliation,
          },
          {
            plan: () =>
              Effect.succeed({ data: {}, effects: [], digest: `sha256:${"0".repeat(64)}` }),
            commit: work,
          },
        ),
        defineOperation(
          {
            operation: "list",
            summary: "List the jobs",
            effect: "read",
            input: z.object({}),
            outputs: [report("Jobs", z.object({}))],
            examples: [{}],
          },
          () => Effect.succeed({}),
        ),
      ],
    });
    return { tool, entered, asked };
  };

  for (const [stage, operation, args] of [
    ["handler", "start", key],
    ["commit", "clean", COMMIT],
  ] as const)
    test(`after an undeclared refusal of the ${stage} the key is unknown: the repeat reconciles`, async () => {
      const { tool, entered, asked } = reconciled(() => Effect.succeed({ outcome: "unknown" }));
      expect((await call(tool, operation, args)).error).toEqual(DEFECT);
      expect((await call(tool, operation, args)).error).toMatchObject({
        code: "JOB_RECONCILIATION_REQUIRED",
      });
      expect([entered.count, asked.count]).toEqual([1, 1]);
    });

  test("a declared code of a reconciler is answered: FAILED settles the key, a refusal keeps it unknown", async () => {
    const failed = reconciled(() => failing("JOB_FAILED"));
    await call(failed.tool, "start", key);
    expect((await call(failed.tool, "start", key)).error).toMatchObject({ code: "JOB_FAILED" });
    expect((await call(failed.tool, "start", key)).error).toMatchObject({ code: "JOB_FAILED" });
    expect(failed.asked.count).toBe(1);
    const refused = reconciled(() => failing("QUEUE_UNAVAILABLE"));
    await call(refused.tool, "start", key);
    for (const _ of [1, 2])
      expect((await call(refused.tool, "start", key)).error).toMatchObject({
        code: "QUEUE_UNAVAILABLE",
      });
    expect(refused.asked.count).toBe(2);
  });

  for (const code of ["ELSEWHERE_DENIED", "INTERNAL", "UNVERIFIABLE"])
    test(`a reconciler's ${code} answers REQUIRED, keeps the key unknown and is observed with that answer`, async () => {
      const seen: Array<Observation> = [];
      const { tool, entered, asked } = reconciled(() => failing(code));
      const handler = toWebHandler(
        fetchHandler(tool, { observe: told((event) => seen.push(event)) }),
      );
      const send = () => handler(post("start", {}, { "idempotency-key": '"k1"' }));
      await send();
      for (const _ of [1, 2]) {
        const response = await send();
        const body = await response.text();
        expect(body).toContain("JOB_RECONCILIATION_REQUIRED");
        expect(body).not.toContain(SECRET);
        expect(seen.at(-1)).toMatchObject({
          status: response.status,
          code: "JOB_RECONCILIATION_REQUIRED",
        });
        expect(seen.at(-1)?.error).toMatchObject({ operation: "start", code });
      }
      expect([entered.count, asked.count]).toEqual([1, 2]);
      expect(lines()).toEqual([]);
    });
});

describe("batches and monitors (F4)", () => {
  /** A CLI batch whose second item fails with `code`. */
  const batch = async (code: string) => {
    let item = 0;
    const { tool, entered } = jobs("handler", () => (item++ === 1 ? failing(code) : undefined));
    const cli = io();
    await Effect.runPromise(runCli(tool, ["run", "--input", "[{},{},{}]", "--json"], cli));
    return { envelope: JSON.parse(cli.out) as JsonObject, entered, err: cli.err };
  };

  test("a batch item reports its declared code", async () => {
    const { envelope, err } = await batch("JOB_FAILED");
    expect(envelope["data"]).toMatchObject({
      items: [
        { status: "written" },
        { status: "failed", error: { code: "JOB_FAILED" } },
        { status: "skipped" },
      ],
    });
    expect(err).toBe("");
  });

  test("an undeclared one reports INTERNAL, skips the rest and is written once", async () => {
    const { envelope, entered, err } = await batch("ELSEWHERE_DENIED");
    expect(envelope["error"]).toMatchObject({
      code: "BATCH_INCOMPLETE",
      message: "item 1 of 3 failed (INTERNAL): 1 written, 1 skipped",
    });
    expect(envelope["data"]).toEqual({
      items: [
        { index: 0, status: "written", data: { n: 1 } },
        { index: 1, status: "failed", error: DEFECT },
        { index: 2, status: "skipped" },
      ],
    });
    expect(entered.count).toBe(2);
    expect(err).toBe("run failed with ELSEWHERE_DENIED, which the operation does not declare\n");
  });

  /** `tasks/get` of the work `w1` whose monitor fails with `code` and the work. */
  const taskOfMonitor = async (code: string) => {
    const WORK = { createdAt: "2026-12-01T09:00:00Z", updatedAt: "2026-12-01T09:00:00Z" };
    const tool = defineTool({
      name: "works",
      version: "1.0.0",
      level: "L2",
      surface: "v1",
      collections: [defineCollection({ collection: "jobs", summary: "Jobs" })],
      operations: [
        defineOperation(
          {
            operation: "jobs.create",
            summary: "Start a job",
            effect: "write",
            idempotency: "appends",
            async: { monitor: "jobs.get" },
            input: z.object({}),
            outputs: [report("Accepted", z.object({ id: z.string() }))],
            examples: [{}],
          },
          () => Effect.succeed(answer({ id: "w1" }, { work: { id: "w1", ...WORK } })),
        ),
        defineOperation(
          {
            operation: "jobs.get",
            summary: "Show a job",
            effect: "read",
            input: z.object({ id: reserved.id, wait: reserved.wait, timeout: reserved.timeout }),
            outputs: [report("Status", z.object({ id: z.string() }))],
            errors: [Listed],
            examples: [{ id: "w1" }],
          },
          () =>
            Effect.fail(
              new ToolFailure({
                code,
                details: { message: "failed", work: { id: "w1", state: "failed", ...WORK } },
              }),
            ) as never,
        ),
      ],
      guides: [{ id: "works", description: "How to follow the work", text: "Follow the task." }],
    });
    return (await Effect.runPromise(
      mcpHandler(tool).handle({
        jsonrpc: "2.0",
        id: 1,
        method: "tasks/get",
        params: { taskId: "w1", _meta: mcpMeta },
      }),
    )) as JsonObject;
  };

  test("a monitor's declared code keeps the task in tasks/get", async () => {
    expect((await taskOfMonitor("JOB_FAILED"))["result"]).toMatchObject({ taskId: "w1" });
  });

  test("a monitor's undeclared code makes tasks/get answer -32603", async () => {
    expect((await taskOfMonitor("ELSEWHERE_DENIED"))["error"]).toMatchObject({ code: -32603 });
  });

  /** A stream that emits `events` ticks, then fails with `code`. */
  const feeding = (events: number, code: string) =>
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
            errors: [Busy],
            outputs: [
              stream("Fed", z.object({ done: z.boolean() }), "Tick", z.object({ n: z.int() })),
            ],
            examples: [{}],
          },
          ({ call }) =>
            Effect.promise(async () => {
              for (let n = 0; n < events; n++) await Effect.runPromise(call.emit({ n }));
            }).pipe(Effect.andThen(failing(code))),
        ),
      ],
    });
  const read = async (tool: Tool) => {
    const response = await toWebHandler(fetchHandler(tool))(get("feed"));
    const text = await response.text();
    return {
      status: response.status,
      type: response.headers.get("content-type"),
      text,
      events: text.split("\n").filter((line) => line.startsWith("event: ")),
    };
  };

  test("a declared refusal before the first event is one envelope", async () => {
    const got = await read(feeding(0, "QUEUE_UNAVAILABLE"));
    expect([got.status, got.type]).toEqual([503, "application/problem+json"]);
  });

  test("an undeclared one before the first event is start and end with 200", async () => {
    const got = await read(feeding(0, "ELSEWHERE_DENIED"));
    expect([got.status, got.type]).toEqual([200, "text/event-stream"]);
    expect(got.events).toEqual(["event: start", "event: end"]);
    expect(got.text).not.toContain(SECRET);
  });

  test("an undeclared one after an event keeps the event and ends in INTERNAL", async () => {
    const got = await read(feeding(1, "ELSEWHERE_DENIED"));
    expect(got.events).toEqual(["event: start", "event: event", "event: end"]);
    expect(got.text).toContain('"code":"INTERNAL"');
    expect(got.text).not.toContain(SECRET);
  });
});

describe("authorize is not judged (F5)", () => {
  const guarded = (code: string) =>
    defineTool({
      name: "gate",
      version: "1.0.0",
      level: "L1",
      surface: "v1",
      errors: [Elsewhere],
      authorize: () => new ToolFailure({ code, details: { message: "no" } }),
      authorizeDiscovery: true,
      operations: [
        defineOperation(
          {
            operation: "ping",
            summary: "Ping",
            effect: "read",
            input: z.object({}),
            outputs: [report("Pong", z.object({}))],
            examples: [{}],
          },
          () => Effect.succeed({}),
        ),
      ],
    });

  test("authorize refuses with a registered code no operation lists, on schema too", async () => {
    const tool = guarded("ELSEWHERE_DENIED");
    for (const operation of ["ping", "schema"])
      expect(await Effect.runPromise(tool.handle("http", { operation }))).toMatchObject({
        envelope: { error: { code: "ELSEWHERE_DENIED", refused: true } },
      });
    expect(lines()).toEqual([]);
  });

  test("a code in no registry is INTERNAL", async () => {
    const tool = guarded("NOWHERE_DENIED");
    for (const operation of ["ping", "schema"])
      expect(await Effect.runPromise(tool.handle("http", { operation }))).toMatchObject({
        envelope: { error: { code: "INTERNAL" } },
      });
  });
});
