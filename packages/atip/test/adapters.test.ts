/**
 * What the recorded exchanges do not show: the CLI's `--input` framing, conflicts, comma lists, help and text mode;
 * HTTP size bounds; MCP framing errors and the stdio transport; a constraint; a plan digest the package computes.
 */
import { describe, expect, test } from "bun:test";
import { Effect, Stream } from "effect";
import { z } from "zod";
import {
  CoreErrors,
  defineOperation,
  defineTool,
  fetchHandler,
  toWebHandler,
  type JsonObject,
  mcpHandler,
  PLAN_DIGEST_PATTERN,
  report,
  runCli,
} from "../src/index.ts";
import { reserved } from "../src/zod.ts";
import { acme } from "./acme.ts";
import { noFile, plain, told } from "./support.ts";

const cli = async (
  argv: ReadonlyArray<string>,
  options: { stdin?: string; tty?: boolean } = {},
) => {
  let stdout = "";
  let stderr = "";
  const exit = await Effect.runPromise(
    runCli(acme(), argv, {
      env: {},
      stdinIsTty: options.tty ?? false,
      readStdin: Effect.sync(() => new TextEncoder().encode(options.stdin ?? "")),
      readFile: noFile,
      stdout: told((chunk) => {
        stdout += typeof chunk === "string" ? chunk : new TextDecoder().decode(chunk);
      }),
      stderr: told((chunk) => {
        stderr += chunk;
      }),
    }),
  );
  const error = () => (JSON.parse(stdout) as { error: Record<string, unknown> }).error;
  return { exit, stdout, stderr, error };
};

describe("CLI", () => {
  test("a control argument inside --input is refused by pointer", async () => {
    const run = await cli(["members", "list", '--input={"team":"core","limit":2}', "--json"]);
    expect(run.exit).toBe(2);
    expect(run.error()).toMatchObject({
      code: "INPUT_INVALID",
      reason: "CONTROL_IN_DOCUMENT",
      field: "/limit",
    });
  });

  test("argv and --input that disagree are INPUT_CONFLICT", async () => {
    const run = await cli(["members", "list", "-t", "core", '--input={"team":"ops"}', "--json"]);
    expect(run.exit).toBe(2);
    expect(run.error()).toMatchObject({ code: "INPUT_CONFLICT", field: "/team" });
  });

  test("a __proto__ key of --input is an unknown argument, and its members are no arguments", async () => {
    const run = await cli([
      "members",
      "list",
      "-t",
      "core",
      '--input={"__proto__":{"limit":2,"all":true}}',
      "--json",
    ]);
    expect(run.exit).toBe(2);
    expect(run.error()).toMatchObject({
      code: "INPUT_INVALID",
      reason: "UNKNOWN_ARGUMENT",
      field: "/__proto__",
    });
  });

  test("an empty piece of a comma list is refused", async () => {
    const run = await cli(["members", "select", "-t", "core", "--tag", "lead,,oncall", "--json"]);
    expect(run.error()).toMatchObject({
      code: "INPUT_INVALID",
      reason: "INVALID_VALUE",
      field: "/tag/1",
    });
  });

  test("an atMostOne constraint names the argument to drop", async () => {
    const run = await cli(["members", "list", "-t", "core", "--limit", "2", "--all", "--json"]);
    expect(run.error()).toMatchObject({
      code: "INPUT_INVALID",
      reason: "CONSTRAINT",
      field: "/all",
    });
  });

  test("an undeclared short option is refused by its letter", async () => {
    const run = await cli(["members", "list", "-x", "--json"]);
    expect(run.error()).toMatchObject({
      code: "INPUT_INVALID",
      reason: "UNKNOWN_ARGUMENT",
      field: "/x",
    });
  });

  test("a batch from NDJSON on stdin runs every item", async () => {
    const run = await cli(["members", "tag", "--input", "-", "--json"], {
      stdin: '{"id":"7","tag":"core"}\n{"id":"8","tag":"lead"}\n',
    });
    expect(run.exit).toBe(0);
    expect(
      JSON.parse(run.stdout).data.items.map((item: { status: string }) => item.status),
    ).toEqual(["written", "unchanged"]);
  });

  test("a batch element that is not an object is refused at its index, a document that is neither at the whole", async () => {
    const array = await cli(["members", "tag", '--input=[{"id":"7","tag":"core"},3]', "--json"]);
    expect(array.exit).toBe(2);
    expect(array.error()).toMatchObject({
      code: "INPUT_INVALID",
      reason: "NOT_OBJECT",
      refused: true,
      field: "/1",
    });
    const first = await cli(["members", "tag", '--input=[3,{"id":"7","tag":"core"},4]', "--json"]);
    expect(first.error()).toMatchObject({ reason: "NOT_OBJECT", field: "/0" });
    const lines = await cli(["members", "tag", "--input", "-", "--json"], {
      stdin: '{"id":"7","tag":"core"}\n"x"\n',
    });
    expect(lines.exit).toBe(2);
    expect(lines.error()).toMatchObject({
      code: "INPUT_INVALID",
      reason: "NOT_OBJECT",
      refused: true,
      field: "/1",
    });
    const scalar = await cli(["members", "tag", "--input", "-", "--json"], { stdin: "7" });
    expect(scalar.error()).toMatchObject({
      code: "INPUT_INVALID",
      reason: "NOT_OBJECT",
      field: "",
    });
  });

  test("--input - on a terminal is refused", async () => {
    const run = await cli(["members", "get", "--input", "-", "--json"], { tty: true });
    expect(run.error()).toMatchObject({ code: "INPUT_INVALID", field: "" });
    expect(run.error()["message"]).toContain("terminal");
  });

  test("the root help names schema, skills list and skills get on its first line", async () => {
    const run = await cli(["--help"]);
    expect(run.exit).toBe(0);
    expect(run.stdout.split("\n")[0]).toContain("`acme schema --json`");
    expect(run.stdout.split("\n")[0]).toContain("`acme skills list`");
    expect(run.stdout.split("\n")[0]).toContain("`acme skills get <ID>`");
  });

  test("an operation's help tells required arguments from optional ones and shows an example", async () => {
    const list = (await cli(["members", "list", "--help"])).stdout;
    expect(list).toContain("  -t, --team TEAM (required)\n");
    expect(list).toContain("  --limit N\n");
    expect(list).toContain(`Example: acme members list '--input={"team":"core"}' --json\n`);
    const lint = (await cli(["lint", "--help"])).stdout;
    expect(lint).toContain("Usage: acme lint [<FILE>] [OPTIONS]\n");
    expect(lint).toContain("Example: acme lint --json\n");
  });

  test("the root help lists the groups, each with its collections", async () => {
    const help = (await cli(["--help"])).stdout;
    expect(help).toContain(
      "\nMembers, users and member filters (directory):\n  members  Team members",
    );
    expect(help.indexOf("  skills  ")).toBeLessThan(help.indexOf("(delivery):"));
  });

  test("--help with --json resolves the words, then points to schema", async () => {
    const run = await cli(["members", "list", "--help", "--json"]);
    expect(run.exit).toBe(2);
    expect(run.error()).toMatchObject({
      code: "INPUT_INVALID",
      field: "",
      hint: { operation: "schema", arguments: { operation: "members.list" } },
    });
    expect((await cli(["members", "lst", "--help", "--json"])).error()["code"]).toBe(
      "OPERATION_NOT_FOUND",
    );
  });

  test("text mode: a refusal prints nothing on stdout and the message on stderr", async () => {
    const run = await cli(["members", "get", "41"]);
    expect(run.exit).toBe(2);
    expect(run.stdout).toBe("");
    expect(run.stderr).toContain("no member has id 41");
  });

  test("--version prints the tool and its version", async () => {
    expect((await cli(["--version"])).stdout).toBe("acme 1.0.0\n");
  });
});

describe("HTTP", () => {
  const fetch = toWebHandler(fetchHandler(acme(), { base: "/api" }));
  const send = (method: string, path: string, body: string) =>
    fetch(
      new Request(`https://acme.example/api/v1/${path}`, {
        method,
        headers: { "content-type": "application/json" },
        body,
      }),
    );

  test("a body over input.maxBytes is 413 before it is parsed", async () => {
    const answer = await send("POST", "build", `{"verbose":${"1".repeat(5000)}}`);
    expect(answer.status).toBe(413);
    expect(((await answer.json()) as { error: unknown }).error).toMatchObject({
      code: "INPUT_TOO_LARGE",
      field: "",
    });
  });

  test("a 401 of any reason carries no Accept-Query, though its route takes QUERY (ATIP-0037 2.2)", async () => {
    const guarded = toWebHandler(
      fetchHandler(acme(), {
        base: "/api",
        authenticate: plain((request) =>
          request.headers.get("authorization") === null
            ? { missing: { message: "no credential", reason: "MISSING" } }
            : { refused: { message: "the credential is not valid", reason: "INVALID" } },
        ),
      }),
    );
    for (const headers of [{}, { authorization: "Bearer nope" }]) {
      const answer = await guarded(
        new Request("https://acme.example/api/v1/members", {
          method: "QUERY",
          headers: { "content-type": "application/json", ...headers },
        }),
      );
      expect(answer.status).toBe(401);
      expect(answer.headers.get("accept-query")).toBeNull();
    }
  });

  test("a handler's 401 carries no Accept-Query on a route that takes QUERY (ATIP-0037 2.2)", async () => {
    const vault = defineTool({
      name: "vault",
      version: "0.1.0",
      level: "L1",
      surface: "v1",
      operations: [
        defineOperation(
          {
            operation: "search",
            summary: "Search the vault",
            effect: "read",
            input: z.object({ q: z.string().describe("The text to find") }),
            outputs: [report("Hits", z.object({ hits: z.number() }))],
            examples: [{ q: "a" }],
          },
          ({ input }) =>
            input.q === "expired"
              ? CoreErrors.AUTHENTICATION_REQUIRED.fail({
                  message: "the session expired",
                  reason: "EXPIRED",
                })
              : Effect.succeed({ hits: 0 }),
        ),
      ],
    });
    const http = toWebHandler(fetchHandler(vault, { base: "/api" }));
    const search = (q: string) =>
      http(
        new Request("https://vault.example/api/v1/search", {
          method: "QUERY",
          headers: { "content-type": "application/json" },
          body: JSON.stringify({ q }),
        }),
      );
    const found = await search("a");
    expect([found.status, found.headers.get("accept-query")]).toEqual([200, "application/json"]);
    const expired = await search("expired");
    expect([expired.status, expired.headers.get("accept-query")]).toEqual([401, null]);
  });

  test("an empty body is the empty input document", async () => {
    const answer = await send("QUERY", "deploys/history", "");
    expect(answer.status).toBe(422);
    expect(((await answer.json()) as { error: unknown }).error).toMatchObject({
      reason: "MISSING_ARGUMENT",
      field: "/group",
    });
  });
});

describe("MCP", () => {
  const mcp = mcpHandler(acme(), { stdio: true });
  /** The protocol fields MCP 2026-07-28 requires on every request (ATIP-0012 2.1). */
  const META = {
    "io.modelcontextprotocol/protocolVersion": "2026-07-28",
    "io.modelcontextprotocol/clientCapabilities": {},
    "io.modelcontextprotocol/clientInfo": { name: "test", version: "1.0.0" },
  };
  const request = (id: number, method: string, params: Record<string, unknown> = {}) =>
    Effect.runPromise(
      mcp.handle({
        jsonrpc: "2.0",
        id,
        method,
        params: { ...params, _meta: { ...META, ...(params["_meta"] as object | undefined) } },
      }),
    );
  const call = (id: number, toolArguments: unknown, name = "read") =>
    request(id, "tools/call", { name, arguments: toolArguments });

  test("the tool's own lines follow the first line of the server's instructions", async () => {
    const instructionsOf = async (own?: string) => {
      const handler = mcpHandler(acme(), own === undefined ? {} : { instructions: own });
      const reply = await Effect.runPromise(
        handler.handle({
          jsonrpc: "2.0",
          id: 1,
          method: "server/discover",
          params: { _meta: META },
        }),
      );
      const result = reply?.["result"] as { instructions: string } | undefined;
      if (result === undefined) throw new Error("missing server/discover result");
      return result.instructions;
    };
    const pointer = await instructionsOf();
    expect(pointer).not.toContain("\n");
    expect(await instructionsOf("Used most:\n- members.list")).toBe(
      `${pointer}\nUsed most:\n- members.list`,
    );
  });

  test("server/discover and tools/list give the ttlMs the deployment chose", async () => {
    const handler = mcpHandler(acme(), { discoveryTtlMs: 30_000 });
    for (const method of ["server/discover", "tools/list"])
      expect(
        await Effect.runPromise(
          handler.handle({ jsonrpc: "2.0", id: 1, method, params: { _meta: META } }),
        ),
      ).toMatchObject({ result: { ttlMs: 30_000 } });
    for (const discoveryTtlMs of [-1, 1.5])
      expect(() => mcpHandler(acme(), { discoveryTtlMs })).toThrow("discoveryTtlMs");
  });

  test("MCP 2026-07-28 alone: server/discover, the protocol fields on every request, -32602 without them, -32022 for another version", async () => {
    const discovered = await request(1, "server/discover");
    expect(discovered).toMatchObject({
      result: {
        resultType: "complete",
        supportedVersions: ["2026-07-28"],
        capabilities: { tools: {} },
        cacheScope: "public",
        ttlMs: 60_000,
        _meta: { "io.modelcontextprotocol/serverInfo": { name: "acme", version: "1.0.0" } },
      },
    });
    const discoveredResult = discovered?.["result"] as { instructions: string } | undefined;
    expect(discoveredResult?.instructions.split("\n")[0]).toContain('{"operation":"schema"}');
    expect(await request(2, "tools/list")).toMatchObject({
      result: { resultType: "complete", ttlMs: 60_000, cacheScope: "public" },
    });
    expect(await call(3, { operation: "members.get", arguments: { id: "7" } })).toMatchObject({
      result: { resultType: "complete", isError: false },
    });
    const initialize = await Effect.runPromise(
      mcp.handle({
        jsonrpc: "2.0",
        id: 4,
        method: "initialize",
        params: { protocolVersion: "2025-11-25", capabilities: {} },
      }),
    );
    expect(initialize).toMatchObject({
      error: { code: -32602, data: { supported: ["2026-07-28"] } },
    });
    expect(initialize?.["result"]).toBeUndefined();
    const noCapabilities = { "io.modelcontextprotocol/protocolVersion": "2026-07-28" };
    expect(
      await Effect.runPromise(
        mcp.handle({
          jsonrpc: "2.0",
          id: 5,
          method: "tools/list",
          params: { _meta: noCapabilities },
        }),
      ),
    ).toMatchObject({ error: { code: -32602 } });
    expect(
      await request(6, "tools/list", {
        _meta: { "io.modelcontextprotocol/protocolVersion": "2025-11-25" },
      }),
    ).toMatchObject({
      error: { code: -32022, data: { supported: ["2026-07-28"], requested: "2025-11-25" } },
    });
    expect(await request(7, "ping")).toMatchObject({ error: { code: -32601 } });
  });

  test("framing errors are JSON-RPC errors", async () => {
    expect(await Effect.runPromise(mcp.handle("{not json"))).toMatchObject({
      error: { code: -32700 },
    });
    expect(await request(1, "prompts/list")).toMatchObject({ error: { code: -32601 } });
    expect(
      await Effect.runPromise(
        mcp.handle({
          jsonrpc: "2.0",
          method: "notifications/cancelled",
          params: { requestId: 1 },
        }),
      ),
    ).toBeUndefined();
  });

  test("stdio carries one message per line, notifications first", async () => {
    const lines: Array<string> = [];
    const input = Stream.make(
      `${JSON.stringify({
        jsonrpc: "2.0",
        id: 1,
        method: "tools/call",
        params: {
          name: "write",
          arguments: { operation: "build", arguments: { verbose: 1 } },
          _meta: { ...META, progressToken: 7 },
        },
      })}\n`,
    );
    await Effect.runPromise(
      mcp.serveStdio(
        input,
        told((line) => lines.push(line)),
      ),
    );
    expect(lines.map((line) => JSON.parse(line).method ?? "response")).toEqual([
      "notifications/progress",
      "notifications/progress",
      "notifications/progress",
      "response",
    ]);
  });

  test("stdio answers a bad line by itself and serves the lines around it, however they are cut", async () => {
    const lines: Array<string> = [];
    const ping = (id: string) =>
      JSON.stringify({ jsonrpc: "2.0", id, method: "tools/list", params: { _meta: META } });
    const bytes = new TextEncoder().encode(`${ping("é")}\r\n{nope\n\n${ping("b")}`);
    // cut inside the two bytes of `é`; the last line has no line break
    const cut = bytes.indexOf(0xa9);
    const input = Stream.make(bytes.subarray(0, cut), bytes.subarray(cut));
    await Effect.runPromise(
      mcp.serveStdio(
        input,
        told((line) => lines.push(line)),
      ),
    );
    expect(lines.map((line) => JSON.parse(line))).toEqual([
      expect.objectContaining({ id: "é", result: expect.anything() }),
      { jsonrpc: "2.0", id: null, error: { code: -32700, message: "Parse error" } },
      expect.objectContaining({ id: "b", result: expect.anything() }),
    ]);
  });

  test("tools/list is the three effect tools", async () => {
    const listed = (await request(1, "tools/list")) as {
      result: { tools: ReadonlyArray<{ name: string; annotations: unknown }> };
    };
    expect(listed.result.tools.map((tool) => [tool.name, tool.annotations])).toEqual([
      ["read", { readOnlyHint: true }],
      ["write", { readOnlyHint: false, destructiveHint: false, idempotentHint: false }],
      ["destructive", { readOnlyHint: false, destructiveHint: true, idempotentHint: false }],
    ]);
  });

  test("operation is an enum of the operations of the tool's effect, in the order of the catalog (ATIP-0040 4.1)", async () => {
    const listed = (await request(1, "tools/list")) as {
      result: {
        tools: ReadonlyArray<{ name: string; inputSchema: { properties: { operation: unknown } } }>;
      };
    };
    const catalog = acme().catalog("mcp", true);
    for (const tool of listed.result.tools) {
      const ids = [...catalog.operations]
        .filter(([, operation]) => operation.document["effect"] === tool.name)
        .map(([id]) => id);
      expect(tool.inputSchema.properties.operation).toEqual({
        type: "string",
        enum: ids,
        "x-mcp-header": "Operation",
      });
    }
    const [read, , destructive] = listed.result.tools.map(
      (tool) => tool.inputSchema.properties.operation as { enum: string[] },
    );
    expect(read?.enum).toContain("schema");
    expect(destructive?.enum).toEqual(["members.delete", "members.prune"]);
  });

  test("an operation outside the enum is still refused by the call, not by the list: OPERATION_NOT_FOUND", async () => {
    const none = (await call(2, { operation: "members.nosuch", arguments: {} })) as {
      result: { structuredContent: { error: { code: string } } };
    };
    expect(none.result.structuredContent.error.code).toBe("OPERATION_NOT_FOUND");
  });

  test("an operation through another effect's tool is WRONG_TOOL", async () => {
    const answer = (await call(2, {
      operation: "members.prune",
      arguments: { team: "core", before: "2020-01-01" },
    })) as {
      result: { isError: boolean; structuredContent: { error: unknown } };
    };
    expect(answer.result.isError).toBe(true);
    expect(answer.result.structuredContent.error).toMatchObject({
      code: "INPUT_INVALID",
      reason: "WRONG_TOOL",
      refused: true,
      field: "/operation",
      hint: { text: "call it through the destructive tool", operation: "members.prune" },
    });
  });

  test("arguments that are not an object are refused, and only an omitted one is {}", async () => {
    for (const given of [[], "bad", null]) {
      const answer = (await call(4, { operation: "schema", arguments: given })) as {
        result: {
          isError: boolean;
          structuredContent: { error: Record<string, unknown>; meta: { operation?: string } };
        };
      };
      expect(answer.result.isError).toBe(true);
      expect(answer.result.structuredContent.error).toMatchObject({
        code: "INPUT_INVALID",
        reason: "NOT_OBJECT",
        refused: true,
        field: "/arguments",
      });
      expect(answer.result.structuredContent.error).not.toHaveProperty("received");
      expect(answer.result.structuredContent.meta.operation).toBe("schema");
    }
    const wrong = (await call(5, { operation: "members.prune", arguments: [] })) as {
      result: { structuredContent: { error: { reason: string } } };
    };
    expect(wrong.result.structuredContent.error.reason).toBe("WRONG_TOOL");
    const omitted = (await call(6, { operation: "schema" })) as { result: { isError: boolean } };
    expect(omitted.result.isError).toBe(false);
  });

  test("the size is judged before the input document is read", async () => {
    for (const given of ["x".repeat(5000), { name: "x".repeat(5000) }]) {
      const answer = (await call(7, { operation: "schema", arguments: given })) as {
        result: {
          structuredContent: { error: Record<string, unknown>; meta: { operation?: string } };
        };
      };
      expect(answer.result.structuredContent.error).toMatchObject({
        code: "INPUT_TOO_LARGE",
        reason: "TOO_MANY_BYTES",
        field: "",
      });
      expect(answer.result.structuredContent.meta.operation).toBe("schema");
    }
  });

  test("discovery is read with the schema operation", async () => {
    const answer = (await call(3, { operation: "schema" })) as {
      result: { structuredContent: { data: { kind: string; binding: string } } };
    };
    expect(answer.result.structuredContent.data).toMatchObject({ kind: "tree", binding: "mcp" });
  });
});

describe("preview and commit", () => {
  let records = 3;
  const pruneSaying = (summary: string) =>
    defineOperation(
      {
        operation: "prune",
        summary,
        effect: "destructive",
        idempotency: "replay-safe",
        input: z.object({ commit: reserved.commit, planDigest: reserved.planDigest }),
        outputs: [report("Pruned", z.object({ committed: z.boolean(), records: z.int() }))],
        examples: [{}],
      },
      {
        plan: () =>
          Effect.succeed({ data: { records }, effects: [{ action: "delete", target: "log" }] }),
        commit: () => Effect.sync(() => ({ records: 0 })),
      },
    );
  const prune = pruneSaying("Delete the log");
  const tool = defineTool({
    name: "logs",
    version: "0.1.0",
    level: "L1",
    surface: "v1",
    operations: [prune],
  });

  test("a tool with no operation of an effect does not list that tool (ATIP-0040 4.1)", () => {
    const listed = tool.toolsList();
    expect(listed.map((entry) => entry["name"])).toEqual(["read", "destructive"]);
    const operations = listed.map(
      (entry) =>
        (entry["inputSchema"] as { properties: { operation: { enum: string[] } } }).properties
          .operation.enum,
    );
    expect(operations).toEqual([["schema"], ["prune"]]);
  });

  test("a described list says what each operation does, all of a tool's or none (ATIP-0040 4.1)", () => {
    const text = (from: typeof tool, described: boolean) =>
      from.toolsList(false, described).map((entry) => String(entry["description"]));
    const [read = "", destructive = ""] = text(tool, true);
    const [, plain = ""] = text(tool, false);
    expect(read).toContain("\nOperations:\nschema: ");
    expect(destructive).toBe(`${plain}\nOperations:\nprune: Delete the log`);
    const saying = (summary: string) =>
      defineTool({
        name: "logs",
        version: "0.1.0",
        level: "L1",
        surface: "v1",
        operations: [pruneSaying(summary)],
      });
    expect(text(saying(`Delete. ${"x".repeat(5000)}`), true)[1]).toBe(
      `${plain}\nOperations:\nprune: Delete`,
    );
    expect(text(saying("x".repeat(4000)), true)[1]).toBe(plain);
  });

  test("a server whose list depends on the caller marks its answers private (ATIP-0012 3.1, ATIP-0040 4.1)", async () => {
    const scope = async (perCaller: boolean, method: string) => {
      const answered = await Effect.runPromise(
        mcpHandler(tool, { perCaller }).handle({
          jsonrpc: "2.0",
          id: 1,
          method,
          params: {
            _meta: {
              "io.modelcontextprotocol/protocolVersion": "2026-07-28",
              "io.modelcontextprotocol/clientCapabilities": {},
            },
          },
        }),
      );
      return (answered as { result: { cacheScope: string } }).result.cacheScope;
    };
    for (const method of ["tools/list", "server/discover"]) {
      expect(await scope(true, method)).toBe("private");
      expect(await scope(false, method)).toBe("public");
    }
  });

  test("a stale commit of a paged plan leads with the first page of the new plan, without the cursor (ATIP-0041 1.3, 1.5)", async () => {
    const paged = defineTool({
      name: "logs",
      version: "0.1.0",
      level: "L1",
      surface: "v1",
      operations: [
        defineOperation(
          {
            operation: "prune",
            summary: "Delete the log",
            effect: "destructive",
            idempotency: "replay-safe",
            input: z.object({
              limit: reserved.limit,
              cursor: reserved.cursor,
              commit: reserved.commit,
              planDigest: reserved.planDigest,
            }),
            outputs: [report("Pruned", z.object({ committed: z.boolean(), records: z.int() }))],
            examples: [{}],
          },
          {
            plan: () =>
              Effect.succeed({ data: { records }, effects: [{ action: "delete", target: "log" }] }),
            commit: () => Effect.sync(() => ({ records: 0 })),
          },
        ),
      ],
    });
    // the commit step of a preview repeats the controls, its cursor included, and the commit accepts it (ATIP-0041 1.5)
    const preview = await Effect.runPromise(
      paged.handle("http", {
        operation: "prune",
        arguments: { limit: 2, cursor: "c2" },
      }),
    );
    const previewed = preview.kind === "envelope" ? preview.envelope : {};
    const step = (previewed["meta"] as { next: Array<{ arguments: { planDigest: string } }> })
      .next[0];
    expect(step?.arguments).toMatchObject({ limit: 2, cursor: "c2", commit: true });
    const committed = await Effect.runPromise(
      paged.handle("http", {
        operation: "prune",
        arguments: step?.arguments as JsonObject,
      }),
    );
    expect(committed.kind === "envelope" && committed.envelope["ok"]).toBe(true);
    const stale = await Effect.runPromise(
      paged.handle("http", {
        operation: "prune",
        arguments: { limit: 2, cursor: "c2", commit: true, planDigest: "sha256:old" },
      }),
    );
    const envelope = stale.kind === "envelope" ? stale.envelope : {};
    expect(envelope["error"]).toMatchObject({ code: "PLAN_STALE", field: "/planDigest" });
    const meta = envelope["meta"] as { next: Array<{ arguments: unknown }> };
    expect(meta.next[0]?.arguments).toEqual({ limit: 2 });
    expect((envelope["error"] as { hint: { arguments: unknown } }).hint.arguments).toEqual({
      limit: 2,
    });
  });

  test("the package computes the digest, and a changed plan is stale", async () => {
    const preview = await Effect.runPromise(
      tool.handle("http", { operation: "prune", arguments: {} }),
    );
    const envelope = preview.kind === "envelope" ? preview.envelope : {};
    const digest = (envelope["data"] as { planDigest: string }).planDigest;
    expect(digest).toMatch(new RegExp(PLAN_DIGEST_PATTERN));
    records = 4;
    const stale = await Effect.runPromise(
      tool.handle("http", {
        operation: "prune",
        arguments: { commit: true, planDigest: digest },
      }),
    );
    expect(stale.kind === "envelope" && stale.envelope["error"]).toMatchObject({
      code: "PLAN_STALE",
      field: "/planDigest",
    });
    const again = await Effect.runPromise(
      tool.handle("http", { operation: "prune", arguments: {} }),
    );
    const fresh = (
      (again.kind === "envelope" ? again.envelope : {})["data"] as { planDigest: string }
    ).planDigest;
    const done = await Effect.runPromise(
      tool.handle("http", {
        operation: "prune",
        arguments: { commit: true, planDigest: fresh },
      }),
    );
    expect(done.kind === "envelope" && done.envelope["data"]).toEqual({
      records: 0,
      committed: true,
    });
  });
});

describe("field selection", () => {
  test("a selected map key named __proto__ is kept (ATIP-0030 3)", async () => {
    const tool = defineTool({
      name: "tags",
      version: "1.0.0",
      level: "L1",
      surface: "v1",
      operations: [
        defineOperation(
          {
            operation: "show",
            summary: "Show the labels",
            effect: "read",
            input: z.object({}),
            outputs: [
              report(
                "Labels",
                {
                  type: "object",
                  properties: {
                    labels: { type: "object", additionalProperties: { type: "integer" } },
                  },
                },
                { fields: { records: "", paths: ["labels"] } },
              ),
            ],
            examples: [{}],
          },
          () => Effect.succeed(JSON.parse('{"labels":{"a":1,"__proto__":2}}') as JsonObject),
        ),
      ],
    });
    const answer = await Effect.runPromise(
      tool.handle("cli", {
        operation: "show",
        arguments: { fields: ["labels.__proto__"] },
      }),
    );
    expect(JSON.stringify(answer.kind === "envelope" && answer.envelope["data"])).toBe(
      '{"labels":{"__proto__":2}}',
    );
  });
});
