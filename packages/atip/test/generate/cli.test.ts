/**
 * `atip-client` run as a process against the reference tool served on a free loopback port and against a saved file:
 * the command's rows of the brief's Acceptance (F1, F1 credential, F3).
 */
import { afterAll, beforeAll, expect, test } from "bun:test";
import { mkdir, mkdtemp, readdir, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { Effect } from "effect";
import { z } from "zod";
import {
  type AnyOperation,
  defineCollection,
  defineOperation,
  defineTool,
  fetchHandler,
  toWebHandler,
  report,
  type Tool,
} from "../../src/index.ts";
import { decoderSource, parseCatalog } from "../../src/generate/index.ts";
import { reserved } from "../../src/zod.ts";
import { acmeTool, newWorld } from "../acme-common.ts";
import { acme, operations } from "../acme.ts";
import { plain } from "../support.ts";

const CLI = new URL("../../src/generate/cli.ts", import.meta.url).pathname;
const TOKEN = "Bearer example-token";
const WRONG = "Bearer wrong-7f3a9c";

type Handler = (request: Request) => Promise<Response>;

const servers: Array<{ stop(force: boolean): unknown }> = [];
const directories: Array<string> = [];

/** `handler` on a free port of the loopback interface: the address `atip-client` takes. */
const serve = (handler: Handler): string => {
  const server = Bun.serve({ hostname: "127.0.0.1", port: 0, fetch: handler });
  servers.push(server);
  return `${server.url.origin}/api/v1`;
};
const served = (tool: Tool): string => serve(toWebHandler(fetchHandler(tool, { base: "/api" })));

/** `acme` where every request needs the credential. */
const closed = (): Handler =>
  toWebHandler(
    fetchHandler(acme(newWorld()), {
      base: "/api",
      authenticate: plain((request) =>
        request.headers.get("authorization") === TOKEN
          ? { caller: "example" }
          : { missing: { message: "the request has no credential of acme's", reason: "MISSING" } },
      ),
    }),
  );

const directory = async (): Promise<string> => {
  const path = await mkdtemp(join(tmpdir(), "atip-client-cli-"));
  directories.push(path);
  return path;
};

/** One run of the command in `cwd`, with no environment but what it needs and `env`. */
const run = async (
  cwd: string,
  argv: ReadonlyArray<string>,
  env: Readonly<Record<string, string>> = {},
) => {
  const child = Bun.spawn([process.execPath, CLI, ...argv], {
    cwd,
    stdout: "pipe",
    stderr: "pipe",
    env: {
      PATH: process.env["PATH"] ?? "",
      HOME: cwd,
      // no transpiler cache under HOME: the tests read what a run left in `cwd`
      BUN_RUNTIME_TRANSPILER_CACHE_PATH: "0",
      ...env,
    },
  });
  const [exit, stdout, stderr] = await Promise.all([
    child.exited,
    new Response(child.stdout).text(),
    new Response(child.stderr).text(),
  ]);
  return { exit, stdout, stderr };
};

/** The exit status, code and message of a run with `--json`. */
const answered = async (
  cwd: string,
  argv: ReadonlyArray<string>,
  env?: Readonly<Record<string, string>>,
) => {
  const { exit, stdout, stderr } = await run(cwd, [...argv, "--json"], env);
  const envelope = JSON.parse(stdout.trim().split("\n").at(-1) ?? "null") as {
    error?: { code: string; message: string };
  } | null;
  return {
    exit,
    code: envelope?.error?.code,
    message: envelope?.error?.message ?? "",
    output: stdout + stderr,
  };
};

const text = (cwd: string, name: string) => readFile(join(cwd, name), "utf8");

/** The client of the reference tool and its saved catalog, each written by the command. */
let url: string;
let client: string;
let catalog: string;

beforeAll(async () => {
  url = served(acme(newWorld()));
  const cwd = await directory();
  for (const argv of [
    ["generate", url, "--out", "client.ts"],
    ["pull", url, "--out", "catalog.json"],
  ]) {
    const { exit, stderr } = await run(cwd, argv);
    if (exit !== 0) throw new Error(`atip-client ${argv[0]} exited ${exit}: ${stderr}`);
  }
  client = await text(cwd, "client.ts");
  catalog = await text(cwd, "catalog.json");
}, 60_000);

afterAll(async () => {
  for (const server of servers) server.stop(true);
  await Promise.all(directories.map((path) => rm(path, { recursive: true, force: true })));
});

// ---------------------------------------------------------------------------------------------------- F1

test("F1: the client of the running server and of its saved catalog are the same bytes, one function an operation", async () => {
  const cwd = await directory();
  await writeFile(join(cwd, "catalog.json"), catalog);
  const { exit } = await run(cwd, ["generate", "catalog.json", "--out", "client.ts"]);
  expect(exit).toBe(0);
  expect(await text(cwd, "client.ts")).toBe(client);
  expect(client.match(/^ {2}(?: {2})?\w+\(input/gm)).toHaveLength(25);
  expect((await readdir(cwd)).toSorted()).toEqual(["catalog.json", "client.ts"]);
}, 30_000);

/** The saved catalog with the data of `quota.get` referring to a schema the document does not hold. */
const dangling = (): string => {
  const saved = JSON.parse(catalog) as {
    openapi: { paths: Record<string, Record<string, unknown>> };
  };
  for (const item of Object.values(saved.openapi.paths))
    for (const operation of Object.values(item) as Array<{
      operationId?: string;
      responses: {
        "200": { content: { "application/json": { schema: { properties: { data: unknown } } } } };
      };
    }>)
      if (operation.operationId === "quota.get")
        operation.responses["200"].content["application/json"].schema.properties.data = {
          $ref: "#/components/schemas/quota.get.Nowhere",
        };
  return JSON.stringify(saved);
};

test("F1: a source that is no atip/2 catalog, or has a $ref to nowhere, is CATALOG_INVALID and writes nothing", async () => {
  const cwd = await directory();
  const sources = {
    "other.json": '{"name": "no catalog"}',
    "text.json": "not JSON",
    "dangling.json": dangling(),
  };
  for (const [name, content] of Object.entries(sources)) await writeFile(join(cwd, name), content);
  const other = serve(async () => Response.json({ openapi: "3.2.0", info: {}, paths: {} }));
  for (const source of [...Object.keys(sources), "absent.json", other]) {
    const answer = await answered(cwd, ["generate", source, "--out", "client.ts"]);
    expect([source, answer.exit, answer.code]).toEqual([source, 2, "CATALOG_INVALID"]);
    if (source === "dangling.json") expect(answer.message).toContain("quota.get");
  }
  expect((await readdir(cwd)).toSorted()).toEqual(Object.keys(sources).toSorted());

  await writeFile(join(cwd, "client.ts"), "kept\n");
  const answer = await answered(cwd, ["generate", "dangling.json", "--out", "client.ts"]);
  expect(answer.exit).toBe(2);
  expect(await text(cwd, "client.ts")).toBe("kept\n");
}, 60_000);

// ---------------------------------------------------------------------------------------------------- F1, decoders

interface QuotaSchema {
  required: Array<string>;
  properties: Record<string, unknown>;
}

/** The saved catalog with the schema of the data of `quota.get` changed. */
const quota = (change: (schema: QuotaSchema) => void): string => {
  const saved = JSON.parse(catalog) as {
    openapi: { components: { schemas: { "quota.get.Quota": QuotaSchema } } };
  };
  change(saved.openapi.components.schemas["quota.get.Quota"]);
  return JSON.stringify(saved);
};

const BOTH = ["--out", "client.ts", "--decoders", "decoders.ts"];

test("F1: with --decoders, the server and its saved catalog give the same bytes of both files", async () => {
  const cwd = await directory();
  await writeFile(join(cwd, "catalog.json"), catalog);
  expect((await run(cwd, ["generate", url, ...BOTH])).exit).toBe(0);
  const saved = ["--out", "saved.ts", "--decoders", "saved-decoders.ts"];
  expect((await run(cwd, ["generate", "catalog.json", ...saved])).exit).toBe(0);
  expect(await text(cwd, "client.ts")).toBe(client);
  const decoders = await text(cwd, "decoders.ts");
  expect(await text(cwd, "saved-decoders.ts")).toBe(decoders);
  expect(decoders).toBe(decoderSource(parseCatalog(JSON.parse(catalog))));
  const check = await run(cwd, ["generate", url, ...BOTH, "--check"]);
  expect([check.exit, check.stderr]).toEqual([0, ""]);
  expect((await readdir(cwd)).toSorted()).toEqual([
    "catalog.json",
    "client.ts",
    "decoders.ts",
    "saved-decoders.ts",
    "saved.ts",
  ]);
}, 60_000);

test("F1: --check compares both files and names the operation that differs", async () => {
  const cwd = await directory();
  await run(cwd, ["generate", url, ...BOTH]);
  const decoders = await text(cwd, "decoders.ts");
  // an integer widened to a number: the types say the same, the decoders do not
  await writeFile(
    join(cwd, "wider.json"),
    quota((schema) => {
      schema.properties["limit"] = { type: "number" };
    }),
  );
  await writeFile(
    join(cwd, "more.json"),
    quota((schema) => {
      schema.properties["reset"] = { type: "string" };
      schema.required.push("reset");
    }),
  );
  const wider = await answered(cwd, ["generate", "wider.json", ...BOTH, "--check"]);
  expect([wider.exit, wider.code]).toEqual([1, "CLIENT_FAILED"]);
  expect(wider.message).toBe("decoders.ts is out of date: changed quota.get");
  const more = await answered(cwd, ["generate", "more.json", ...BOTH, "--check"]);
  expect(more.message).toBe(
    "client.ts is out of date: changed quota.get; decoders.ts is out of date: changed quota.get",
  );
  expect(await text(cwd, "client.ts")).toBe(client);
  expect(await text(cwd, "decoders.ts")).toBe(decoders);

  await rm(join(cwd, "decoders.ts"));
  const missing = await answered(cwd, ["generate", url, ...BOTH, "--check"]);
  expect(missing.exit).toBe(1);
  expect(missing.message).toStartWith("decoders.ts is missing: added build, ");
}, 60_000);

test("F1: a schema with no decoder is CATALOG_INVALID, names the operation and writes neither file", async () => {
  const cwd = await directory();
  await writeFile(
    join(cwd, "shaped.json"),
    quota((schema) => {
      schema.properties["limit"] = { allOf: [{ type: "integer" }] };
    }),
  );
  const refused = await answered(cwd, ["generate", "shaped.json", ...BOTH]);
  expect([refused.exit, refused.code]).toEqual([2, "CATALOG_INVALID"]);
  expect(refused.message).toContain("quota.get");
  const same = ["generate", "shaped.json", "--out", "client.ts", "--decoders", "./client.ts"];
  const twice = await answered(cwd, same);
  expect([twice.exit, twice.code]).toEqual([2, "INPUT_INVALID"]);
  expect(await readdir(cwd)).toEqual(["shaped.json"]);
}, 30_000);

test("F1: a place that is a directory is refused, and neither file is written", async () => {
  const cwd = await directory();
  await writeFile(
    join(cwd, "saved.json"),
    quota(() => {}),
  );
  await mkdir(join(cwd, "decoders.ts"));
  const refused = await answered(cwd, ["generate", "saved.json", ...BOTH]);
  expect([refused.exit, refused.code]).toEqual([2, "INPUT_INVALID"]);
  expect(refused.message).toBe("cannot write decoders.ts (EISDIR)");
  expect((await readdir(cwd)).sort()).toEqual(["decoders.ts", "saved.json"]);
}, 30_000);

test("F1: a server that cannot be reached is SERVER_UNAVAILABLE and writes nothing", async () => {
  const cwd = await directory();
  const server = Bun.serve({ hostname: "127.0.0.1", port: 0, fetch: () => new Response() });
  const gone = `${server.url.origin}/api/v1`;
  await server.stop(true);
  for (const command of ["generate", "pull"]) {
    const answer = await answered(cwd, [command, gone, "--out", "out"]);
    expect([answer.exit, answer.code]).toEqual([2, "SERVER_UNAVAILABLE"]);
  }
  expect(await readdir(cwd)).toEqual([]);
}, 30_000);

// ---------------------------------------------------------------------------------------------------- F1, credential

test("F1 credential: a closed server is read with --credential-env", async () => {
  const cwd = await directory();
  const argv = [serve(closed()), "--out", "client.ts", "--credential-env", "ACME_TOKEN"];
  const { exit } = await run(cwd, ["generate", ...argv], { ACME_TOKEN: TOKEN });
  expect(exit).toBe(0);
  expect(await text(cwd, "client.ts")).toBe(client);
}, 30_000);

test("F1 credential: without the credential, or with its variable unset, CREDENTIAL_REQUIRED and nothing written", async () => {
  const cwd = await directory();
  const address = serve(closed());
  const none = await answered(cwd, ["generate", address, "--out", "client.ts"]);
  expect([none.exit, none.code]).toEqual([2, "CREDENTIAL_REQUIRED"]);
  const unset = await answered(cwd, [
    "pull",
    address,
    "--out",
    "catalog.json",
    "--credential-env",
    "ACME_UNSET",
  ]);
  expect([unset.exit, unset.code]).toEqual([2, "CREDENTIAL_REQUIRED"]);
  expect(unset.message).toContain("ACME_UNSET");
  expect(await readdir(cwd)).toEqual([]);
}, 30_000);

test("F1 credential: no output and no written file holds the value of the variable", async () => {
  const cwd = await directory();
  const handler = closed();
  const address = serve(handler);
  // a server that puts what it was sent into what it serves
  const echo = serve(async (request) => {
    const response = await handler(request);
    if (!request.url.endsWith("/openapi.json") || !response.ok) return response;
    const document = (await response.json()) as { info: { description: string } };
    document.info.description = request.headers.get("authorization") ?? "";
    return Response.json(document);
  });
  await writeFile(join(cwd, "stale.ts"), "stale\n");
  const credential = ["--credential-env", "ACME_TOKEN"];
  const runs: ReadonlyArray<readonly [ReadonlyArray<string>, string, number]> = [
    [["generate", address, "--out", "client.ts"], TOKEN, 0],
    [["pull", address, "--out", "catalog.json"], TOKEN, 0],
    [["generate", address, "--out", "stale.ts", "--check"], TOKEN, 1],
    [["generate", address, "--out", "refused.ts"], WRONG, 2],
    [["pull", echo, "--out", "echo.json"], TOKEN, 2],
  ];
  const printed: Array<string> = [];
  for (const [argv, value, expected] of runs)
    for (const mode of [[], ["--json"]]) {
      const { exit, stdout, stderr } = await run(cwd, [...argv, ...credential, ...mode], {
        ACME_TOKEN: value,
      });
      expect([argv, exit]).toEqual([argv, expected]);
      printed.push(stdout, stderr);
    }
  const files = await readdir(cwd);
  expect(files.toSorted()).toEqual(["catalog.json", "client.ts", "stale.ts"]);
  for (const name of files) printed.push(await text(cwd, name));
  const all = printed.join("\n");
  expect(all).not.toContain("example-token");
  expect(all).not.toContain("wrong-7f3a9c");
}, 60_000);

// ---------------------------------------------------------------------------------------------------- F3

/** `acme`'s operations with the input of each made again by `shape`. */
const reshaped = (
  shape: (id: string, input: z.ZodObject) => z.ZodType,
): ReadonlyArray<AnyOperation> =>
  operations(newWorld()).map((operation) => ({
    ...operation,
    spec: {
      ...operation.spec,
      input: shape(operation.spec.operation as string, operation.spec.input as z.ZodObject),
    },
  }));

/** `tool` as another release of it serves it. */
const released = (tool: Tool, version: string): Tool => ({
  ...tool,
  version,
  catalog: (binding, stdio) => ({ ...tool.catalog(binding, stdio), toolVersion: version }),
});

test("F3: two runs give equal bytes, and a new toolVersion or another order of the declarations changes none", async () => {
  const cwd = await directory();
  await run(cwd, ["pull", url, "--out", "again.json"]);
  expect(await text(cwd, "again.json")).toBe(catalog);

  const reversed = acmeTool(
    reshaped((_, input) => z.object(Object.fromEntries(Object.entries(input.shape).toReversed()))),
  );
  const other = served(released(reversed, "2.0.0"));
  await run(cwd, ["pull", other, "--out", "other.json"]);
  expect(await text(cwd, "other.json")).toContain('"version": "2.0.0"');
  await writeFile(join(cwd, "client.ts"), client);
  const check = await run(cwd, ["generate", other, "--out", "client.ts", "--check"]);
  expect([check.exit, check.stderr]).toEqual([0, ""]);
  await run(cwd, ["generate", other, "--out", "other.ts"]);
  expect(await text(cwd, "other.ts")).toBe(client);
}, 60_000);

/** `--check` of `committed` against `source`: the answer, and that the file stayed as it was. */
const checked = async (committed: string, source: string) => {
  const cwd = await directory();
  await writeFile(join(cwd, "client.ts"), committed);
  const answer = await answered(cwd, ["generate", source, "--out", "client.ts", "--check"]);
  expect(await text(cwd, "client.ts")).toBe(committed);
  expect(await readdir(cwd)).toEqual(["client.ts"]);
  return answer;
};

/** `client` with `from` changed to `to`, which must be there. */
const edited = (from: string | RegExp, to: string): string => {
  const changed = client.replace(from, to);
  expect(changed).not.toBe(client);
  return changed;
};

test("F3: one changed byte exits 1 with CLIENT_FAILED and names the file and the operation", async () => {
  // a byte of the doc comment of members.get
  const comment = await checked(
    edited(/\/\*\* (?=.*\n {4}get\(input: MembersGetInput)/, "/**  "),
    url,
  );
  expect([comment.exit, comment.code]).toEqual([1, "CLIENT_FAILED"]);
  expect(comment.message).toBe("client.ts is out of date: changed members.get");

  // a byte of a type of the operation's own
  const own = await checked(
    edited("export type MembersGetInput = ", "export type MembersGetInput =  "),
    url,
  );
  expect(own.message).toBe("client.ts is out of date: changed members.get");

  // a byte of a type that `schema` reaches through another
  const shared = await checked(
    edited("export type AtipCatalogError = ", "export type AtipCatalogError =  "),
    url,
  );
  expect([shared.exit, shared.code]).toEqual([1, "CLIENT_FAILED"]);
  expect(shared.message).toMatch(/: changed (.*, )?schema(,|$)/);

  // a byte outside every operation
  const header = await checked(edited("Do not edit", "Do not  edit"), url);
  expect([header.exit, header.code]).toEqual([1, "CLIENT_FAILED"]);
  expect(header.message).toBe("client.ts is out of date: line 1 differs, outside every operation");
}, 60_000);

test("F3: a missing file exits 1, names every operation as added, and is not written", async () => {
  const cwd = await directory();
  const answer = await answered(cwd, ["generate", url, "--out", "client.ts", "--check"]);
  expect([answer.exit, answer.code]).toEqual([1, "CLIENT_FAILED"]);
  expect(answer.message).toStartWith("client.ts is missing: added build, ");
  expect(answer.message).toContain("members.get");
  expect(await readdir(cwd)).toEqual([]);
}, 30_000);

test("F3: a new argument exits 1 and names the operation; the same client and server exit 0", async () => {
  const same = await checked(client, url);
  expect([same.exit, same.code]).toEqual([0, undefined]);

  const wider = acmeTool(
    reshaped((id, input) =>
      id === "members.find"
        ? input.extend({ exact: z.boolean().optional().describe("Match the whole name only") })
        : input,
    ),
  );
  const answer = await checked(client, served(wider));
  expect([answer.exit, answer.code]).toEqual([1, "CLIENT_FAILED"]);
  expect(answer.message).toBe("client.ts is out of date: changed members.find");
}, 60_000);

test("F3: operations the committed file lacks or has beyond the catalog are named as added and removed", async () => {
  const lacking = await checked(edited(/^ {2}"quota\.get": .*\n/m, ""), url);
  expect(lacking.message).toBe("client.ts is out of date: added quota.get");

  const beyond = await checked(
    edited(
      /^const ROWS.*\n/m,
      '$&  "members.ban": ["POST", "/v1/members/{id}/ban", 0, 0, [0], [1]],\n',
    ),
    url,
  );
  expect(beyond.message).toBe("client.ts is out of date: removed members.ban");
}, 30_000);

/** A tool of `get` operations of the collections `names`, or of the root operation `then`. */
const clashing = (names: ReadonlyArray<string>): Tool =>
  defineTool({
    name: "clash",
    version: "1.0.0",
    level: "L1",
    surface: "v1",
    collections: names.map((name) => defineCollection({ collection: name, summary: "Things" })),
    operations:
      names.length === 0
        ? [
            defineOperation(
              {
                operation: "then",
                summary: "Answer nothing",
                effect: "read",
                input: z.object({}),
                outputs: [report("Done", z.object({}))],
                examples: [{}],
              },
              () => Effect.succeed({}),
            ),
          ]
        : names.map((name) =>
            defineOperation(
              {
                operation: `${name}.get`,
                summary: "Show one",
                effect: "read",
                input: z.object({ id: reserved.id }),
                outputs: [report("Thing", z.object({ id: z.string() }))],
                examples: [{ id: "7" }],
              },
              ({ input }) => Effect.succeed({ id: input.id }),
            ),
          ),
  });

test("F3: a-1.get beside a1.get, and a root operation then, are CATALOG_INVALID and write nothing", async () => {
  const cwd = await directory();
  for (const [names, operation] of [
    [["a-1", "a1"], "a1.get"],
    [[], "then"],
  ] as const) {
    const answer = await answered(cwd, ["generate", served(clashing(names)), "--out", "client.ts"]);
    expect([answer.exit, answer.code]).toEqual([2, "CATALOG_INVALID"]);
    expect(answer.message).toContain(operation);
  }
  expect(await readdir(cwd)).toEqual([]);
}, 30_000);
