/**
 * Requests at the edges of the profile and the surfaces, which the recorded exchanges do not show: `include` options,
 * `where` values nested as deep as their bytes allow, a client-chosen `id` on `create` and a collection action, paths
 * the router takes as they come, a dry run of an operation that accepts work, a body its framing does not announce, a
 * CLI `--sort` path with a comma in a bracketed key, a cursor carried to another caller or context, the validation
 * classes of a document that breaks two of them, the violations of one class listed together, and the package's own
 * `search` ranking.
 */
import { readdirSync, readFileSync } from "node:fs";
import { describe, expect, test } from "bun:test";
import { Effect } from "effect";
import { z } from "zod";
import {
  answer,
  CoreErrors,
  defineCollection,
  defineOperation,
  defineTool,
  fetchHandler,
  toWebHandler,
  type JsonObject,
  renderHttpStep,
  report,
  runCli,
} from "../src/index.ts";
import { reserved, sharedArgument } from "../src/zod.ts";
import { acme } from "./acme.ts";
import { noFile, plain, told } from "./support.ts";

const errorOf = (answer: { kind: string; envelope?: JsonObject }) =>
  answer.kind === "envelope" ? answer.envelope?.["error"] : undefined;

describe("include options are checked as the Include schema says (ATIP-0032 2 and 3)", () => {
  const list = (include: unknown) =>
    Effect.runPromise(
      acme().handle("http", {
        operation: "members.list",
        arguments: { team: "core", include: include as JsonObject },
      }),
    );

  test("a limit that is no integer from 1 to the relation's maxLimit is INVALID_VALUE at its pointer", async () => {
    for (const limit of [0, -5, 1.5, "5", null, 21])
      expect(errorOf(await list({ owners: { limit } }))).toMatchObject({
        code: "INPUT_INVALID",
        reason: "INVALID_VALUE",
        field: "/include/owners/limit",
      });
    expect(errorOf(await list({ owners: { limit: 20 } }))).toBeUndefined();
  });

  test("fields that is no list of field paths is INVALID_VALUE at its pointer", async () => {
    for (const fields of ["name", 123, null, { name: true }])
      expect(errorOf(await list({ owners: { fields } }))).toMatchObject({
        code: "INPUT_INVALID",
        reason: "INVALID_VALUE",
        field: "/include/owners/fields",
      });
    expect(errorOf(await list({ owners: { fields: [7] } }))).toMatchObject({
      reason: "INVALID_VALUE",
      field: "/include/owners/fields/0",
    });
  });
});

describe("a where nested as deep as input.maxBytes allows is refused, not a crash (ATIP-0031 4)", () => {
  const list = (text: string) =>
    Effect.runPromise(
      acme().handle(
        "http",
        { operation: "members.list", arguments: JSON.parse(text) as JsonObject },
        { bytes: text.length },
      ),
    );

  test("5000 nested $not are TOO_COMPLEX", async () => {
    const where = `${'{"$not":'.repeat(5000)}{"name":"Ada"}${"}".repeat(5000)}`;
    expect(errorOf(await list(`{"team":"core","where":${where}}`))).toMatchObject({
      code: "INPUT_TOO_LARGE",
      reason: "TOO_COMPLEX",
      field: "/where",
    });
  });

  test("a field value of 20000 nested arrays, bare or as an operand, is INVALID_VALUE", async () => {
    const deep = `${"[".repeat(20_000)}1${"]".repeat(20_000)}`;
    expect(errorOf(await list(`{"team":"core","where":{"name":${deep}}}`))).toMatchObject({
      reason: "INVALID_VALUE",
      field: "/where/name",
    });
    expect(errorOf(await list(`{"team":"core","where":{"name":{"$in":${deep}}}}`))).toMatchObject({
      reason: "INVALID_VALUE",
      field: "/where/name/$in",
    });
  });
});

/** A collection whose `create` takes a client-chosen `id`, a collection action that looks one up, and a list that pages. */
const notesTool = (
  seen: { sort?: unknown } = {},
  environment: { account: string } = { account: "main" },
  minor: "2.0" | "2.1" = "2.0",
  extraNext?: ReadonlyArray<{
    readonly operation: string;
    readonly arguments: JsonObject;
    readonly reason?: string;
  }>,
) => {
  const Note = z.object({ id: z.string(), title: z.string() });
  return defineTool({
    name: "notes",
    version: "1.0.0",
    level: "L1",
    surface: "v1",
    ...(minor === "2.1"
      ? { groups: [{ group: "all", summary: "All collections", collections: ["notes"] }] }
      : {}),
    collections: [
      defineCollection({
        collection: "notes",
        summary: "Notes: create, find, get, list",
        query: {
          defaultSort: ["title"],
          fields: [
            {
              name: 'attributes["a,b"]',
              operators: ["$eq"],
              sortable: true,
              help: "An attribute whose key holds a comma",
            },
            { name: "title", operators: ["$eq"], sortable: true, help: "The title" },
          ],
          limits: { depth: 1, conditions: 4, listItems: 10, maxLimit: 50 },
        },
      }),
    ],
    operations: [
      defineOperation(
        {
          operation: "notes.create",
          summary: "Create a note",
          effect: "write",
          idempotency: "appends",
          input: z.object({
            id: z.string().optional().describe("The new note's id, when the caller chooses it"),
            title: z.string().describe("The title"),
          }),
          outputs: [report("Note", Note)],
          examples: [{ title: "Plans" }],
        },
        ({ input }) => Effect.succeed({ id: input.id ?? "n9", title: input.title }),
      ),
      defineOperation(
        {
          operation: "notes.find",
          summary: "Find a note by the id its author chose",
          effect: "read",
          on: "collection",
          input: z.object({ id: z.string().describe("The id the author chose") }),
          outputs: [report("Found", z.object({ found: z.boolean() }))],
          examples: [{ id: "n1" }],
        },
        ({ input }) => Effect.succeed({ found: input.id === "n1" }),
      ),
      defineOperation(
        {
          operation: "notes.get",
          summary: "Show a note",
          effect: "read",
          input: z.object({ id: reserved.id }),
          outputs: [report("Note", Note)],
          examples: [{ id: "n1" }],
        },
        ({ input }) => Effect.succeed({ id: input.id, title: "Plans" }),
      ),
      defineOperation(
        {
          operation: "notes.list",
          summary: "List the notes of the account",
          effect: "read",
          input: z.object({
            limit: reserved.limit,
            cursor: reserved.cursor,
            all: reserved.all,
            where: reserved.where,
            sort: reserved.sort,
          }),
          outputs: [report("Notes", z.object({ items: z.array(Note) }))],
          examples: [{}],
          // the account comes from the environment, not from an argument
          context: () => Effect.succeed({ account: environment.account }),
        },
        ({ call, input }) => {
          seen.sort = input.sort;
          // the cursor is bound to the caller and the context it was issued for (ATIP-0028 1.2)
          const binding = `${call.caller ?? ""}/${String(call.context?.["account"])}`;
          if (
            input.cursor !== undefined &&
            input.cursor !== Buffer.from(binding).toString("base64url")
          )
            return CoreErrors.CURSOR_INVALID.fail({
              message: "the cursor was issued to another caller or context",
              reason: "FOREIGN",
              field: "/cursor",
            });
          const page =
            input.cursor === undefined
              ? { returned: 1, nextCursor: Buffer.from(binding).toString("base64url") }
              : { returned: 1 };
          return Effect.succeed(
            answer(
              { items: [{ id: "n1", title: "Plans" }] },
              { page, ...(extraNext === undefined ? {} : { next: extraNext }) },
            ),
          );
        },
      ),
    ],
  });
};

describe("a client-chosen id on create and on a collection action is a body argument (ATIP-0018 1.5)", () => {
  const http = toWebHandler(fetchHandler(notesTool(), { base: "/api" }));
  const send = (method: string, path: string, body: JsonObject) =>
    http(
      new Request(`https://notes.example/api/v1/${path}`, {
        method,
        headers: { "content-type": "application/json" },
        body: JSON.stringify(body),
      }),
    );

  test("it travels in the body over HTTP", async () => {
    const created = await send("POST", "notes", { id: "n1", title: "Plans" });
    expect(created.status).toBe(201);
    expect(created.headers.get("location")).toBe("/api/v1/notes/n1");
    expect(((await created.json()) as { data: unknown }).data).toEqual({
      id: "n1",
      title: "Plans",
    });
    const found = await send("QUERY", "notes/find", { id: "n1" });
    expect(found.status).toBe(200);
    expect(((await found.json()) as { data: unknown }).data).toEqual({ found: true });
  });

  test("OpenAPI puts it in the request body, and a read that requires it takes QUERY alone", () => {
    const paths = notesTool().openApi()["paths"] as Record<string, Record<string, JsonObject>>;
    const bodyOf = (path: string, method: string) => {
      const requestBody = paths[path]?.[method]?.["requestBody"] as JsonObject | undefined;
      const content = requestBody?.["content"] as Record<string, JsonObject> | undefined;
      return content?.["application/json"]?.["schema"] as JsonObject;
    };
    expect(Object.keys(bodyOf("/v1/notes", "post")["properties"] as JsonObject)).toContain("id");
    expect(bodyOf("/v1/notes/find", "query")["required"]).toEqual(["id"]);
    expect(Object.keys(paths["/v1/notes/find"] ?? {})).toEqual(["query"]);
  });

  test("a step renders it into the body", () => {
    const catalog = notesTool().catalog("http");
    expect(
      renderHttpStep(
        catalog,
        { operation: "notes.create", arguments: { id: "n1", title: "Plans" } },
        "/api",
      ),
    ).toMatchObject({
      method: "POST",
      path: "/api/v1/notes",
      body: { id: "n1", title: "Plans" },
    });
    expect(
      renderHttpStep(catalog, { operation: "notes.find", arguments: { id: "n1" } }),
    ).toMatchObject({ method: "QUERY", path: "/v1/notes/find", body: { id: "n1" } });
  });
});

describe("paths are taken as the Request holds them (ATIP-0037 1.3)", () => {
  const http = toWebHandler(fetchHandler(acme(), { base: "/api" }));
  const get = (path: string) => http(new Request(`https://acme.example/api/v1/${path}`));

  test("an encoded slash is decoded once into the id and refused there", async () => {
    const answer = await get("members/%2F");
    expect(answer.status).toBe(422);
    expect(((await answer.json()) as { error: unknown }).error).toMatchObject({
      code: "INPUT_INVALID",
      field: "/id",
    });
  });

  test("an empty segment matches nothing", async () => {
    const answer = await http(new Request("https://acme.example/api/v1//members"));
    expect(answer.status).toBe(404);
  });

  test("a step refuses an id or parent that cannot travel in a path, or that names an action of its collection (ATIP-0037 4 step 1)", () => {
    const catalog = acme().catalog("http");
    for (const id of [".", "..", "a/b", "a#b", "a b", "a%3Ab", "", "find"])
      expect(() =>
        renderHttpStep(catalog, { operation: "members.get", arguments: { id } }),
      ).toThrow("ATIP-0037 4 step 1");
    expect(() =>
      renderHttpStep(catalog, { operation: "comments.list", arguments: { parent: "recent" } }),
    ).toThrow("ATIP-0037 4 step 1");
    expect(renderHttpStep(catalog, { operation: "members.get", arguments: { id: "7" } }).path).toBe(
      "/v1/members/7",
    );
    for (const id of ["sha256:9f2c1ab4", "name@1.0"])
      expect(renderHttpStep(catalog, { operation: "members.get", arguments: { id } }).path).toBe(
        `/v1/members/${id}`,
      );
  });

  test("a step of a delete drops no argument its request cannot carry (ATIP-0037 4 step 5)", () => {
    expect(() =>
      renderHttpStep(acme().catalog("http"), {
        operation: "members.delete",
        arguments: { id: "7", why: "left" },
      }),
    ).toThrow("members.delete: why has no place in a DELETE request");
  });
});

describe("a dry run of an operation that accepts work accepts none: 200, not 202 (ATIP-0014 Table T3)", () => {
  const WORK = { createdAt: "2026-12-01T09:00:00Z", updatedAt: "2026-12-01T09:00:00Z" };
  const jobs = defineTool({
    name: "jobs",
    version: "1.0.0",
    level: "L2",
    surface: "v1",
    collections: [defineCollection({ collection: "jobs", summary: "Jobs: create, get" })],
    operations: [
      defineOperation(
        {
          operation: "jobs.create",
          summary: "Start a job",
          effect: "write",
          idempotency: "appends",
          async: { monitor: "jobs.get" },
          input: z.object({ dryRun: reserved.dryRun }),
          outputs: [report("Job", z.object({ id: z.string() }))],
          examples: [{}],
        },
        ({ input }) =>
          Effect.succeed(
            input.dryRun === true
              ? { id: "j1" }
              : answer({ id: "j1" }, { work: { id: "j1", ...WORK } }),
          ),
      ),
      defineOperation(
        {
          operation: "jobs.get",
          summary: "Show a job",
          effect: "read",
          input: z.object({ id: reserved.id, wait: reserved.wait, timeout: reserved.timeout }),
          outputs: [report("Job", z.object({ id: z.string() }))],
          examples: [{ id: "j1" }],
        },
        ({ input }) =>
          Effect.succeed(
            answer({ id: input.id }, { work: { id: input.id, state: "working", ...WORK } }),
          ),
      ),
    ],
    guides: [
      { id: "jobs", description: "How to follow a job", text: "Start a job, then follow it." },
    ],
  });
  const post = (body: JsonObject) =>
    toWebHandler(fetchHandler(jobs))(
      new Request("https://jobs.example/v1/jobs", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify(body),
      }),
    );

  test("over HTTP", async () => {
    const dry = await post({ dryRun: true });
    expect(dry.status).toBe(200);
    expect(dry.headers.get("location")).toBeNull();
    const accepted = await post({});
    expect(accepted.status).toBe(202);
    expect(accepted.headers.get("location")).toBe("/v1/jobs/j1");
  });

  test("in OpenAPI", () => {
    const paths = jobs.openApi()["paths"] as Record<string, Record<string, JsonObject>>;
    expect(Object.keys(paths["/v1/jobs"]?.["post"]?.["responses"] as JsonObject)).toEqual(
      expect.arrayContaining(["200", "202"]),
    );
  });
});

describe("a monitor requires no argument but id (ATIP-0044 1.1)", () => {
  const WORK = { createdAt: "2026-12-01T09:00:00Z", updatedAt: "2026-12-01T09:00:00Z" };
  const tool = (monitorInput: z.ZodObject, example: JsonObject) =>
    defineTool({
      name: "jobs",
      version: "1.0.0",
      level: "L2",
      surface: "v1",
      collections: [defineCollection({ collection: "jobs", summary: "Jobs: create, get" })],
      operations: [
        defineOperation(
          {
            operation: "jobs.create",
            summary: "Start a job",
            effect: "write",
            idempotency: "appends",
            async: { monitor: "jobs.get" },
            input: z.object({}),
            outputs: [report("Job", z.object({ id: z.string() }))],
            examples: [{}],
          },
          () => Effect.succeed(answer({ id: "j1" }, { work: { id: "j1", ...WORK } })),
        ),
        defineOperation(
          {
            operation: "jobs.get",
            summary: "Show a job",
            effect: "read",
            input: monitorInput,
            outputs: [report("Job", z.object({ id: z.string() }))],
            examples: [example],
          },
          ({ input }) =>
            Effect.succeed(
              answer(
                { id: String(input["id"]) },
                { work: { id: String(input["id"]), state: "working", ...WORK } },
              ),
            ),
        ),
      ],
      guides: [
        { id: "jobs", description: "How to follow a job", text: "Start a job, then follow it." },
      ],
    });

  test("a monitor that requires another argument is refused when the tool is defined", () => {
    expect(() =>
      tool(
        z.object({
          id: reserved.id,
          wait: reserved.wait,
          timeout: reserved.timeout,
          team: z.string().describe("The team"),
        }),
        { id: "j1", team: "core" },
      ),
    ).toThrow(/jobs.create: async.monitor jobs.get requires team/);
  });

  test("a monitor that takes id, wait and timeout is accepted", () => {
    expect(() =>
      tool(z.object({ id: reserved.id, wait: reserved.wait, timeout: reserved.timeout }), {
        id: "j1",
      }),
    ).not.toThrow();
  });
});

describe("a body is what the request holds, not what its headers say (ATIP-0037 3.3, ATIP-0038 2)", () => {
  const http = toWebHandler(fetchHandler(acme(), { base: "/api" }));
  const empty = () => new ReadableStream<Uint8Array>({ start: (controller) => controller.close() });
  const request = (
    method: string,
    path: string,
    init: { headers?: Record<string, string>; body?: ReadableStream<Uint8Array> | string } = {},
  ) =>
    http(
      new Request(`https://acme.example/api/v1/${path}`, {
        method,
        duplex: "half",
        ...init,
      } as RequestInit),
    );

  test("a GET or DELETE whose stream is empty and whose length nobody declared carries no body", async () => {
    expect((await request("GET", "quota", { body: empty() })).status).toBe(
      (await request("GET", "quota")).status,
    );
    const without = await request("DELETE", "members/7");
    expect((await request("DELETE", "members/7", { body: empty() })).status).toBe(without.status);
    expect(without.status).not.toBe(400);
  });

  test("bytes behind a Content-Length of 0 or of no number still meet input.maxBytes", async () => {
    // `build` takes a body of at most 4096 bytes
    for (const length of ["0", "abc"]) {
      const answer = await request("POST", "build", {
        headers: { "content-type": "application/json", "content-length": length },
        body: " ".repeat(100_000),
      });
      expect(answer.status).toBe(413);
    }
  });

  test("and a GET with bytes behind a Content-Length of 0 carries a body", async () => {
    expect(
      (await request("GET", "quota", { headers: { "content-length": "0" }, body: "{}" })).status,
    ).toBe(400);
  });
});

describe("CLI --sort splits as --fields does (ATIP-0031 5, ATIP-0029 1)", () => {
  test("a comma inside a bracketed key stays in its path", async () => {
    const seen: { sort?: unknown } = {};
    let stdout = "";
    const exit = await Effect.runPromise(
      runCli(notesTool(seen), ["notes", "list", '--sort=-attributes["a,b"],title', "--json"], {
        env: {},
        stdinIsTty: true,
        readStdin: Effect.sync(() => new Uint8Array()),
        readFile: noFile,
        stdout: told((chunk) => {
          stdout += typeof chunk === "string" ? chunk : new TextDecoder().decode(chunk);
        }),
        stderr: () => Effect.void,
      }),
    );
    expect({ exit, stdout: stdout.slice(0, 200) }).toMatchObject({ exit: 0 });
    expect(seen.sort).toEqual(['-attributes["a,b"]', "title"]);
  });
});

describe("a cursor is bound to the caller and the context it was issued for (ATIP-0028 1.2)", () => {
  const environment = { account: "main" };
  const http = toWebHandler(
    fetchHandler(notesTool({}, environment), {
      base: "/api",
      authenticate: plain((request) => ({
        caller: request.headers.get("authorization") ?? "anonymous",
      })),
    }),
  );
  const list = async (caller: string, cursor?: string) => {
    const query = cursor === undefined ? "" : `?cursor=${cursor}`;
    const response = await http(
      new Request(`https://notes.example/api/v1/notes${query}`, {
        headers: { authorization: caller },
      }),
    );
    return (await response.json()) as {
      error?: { code: string };
      meta: { page?: { nextCursor?: string }; context?: JsonObject };
    };
  };

  test("the caller it was issued to pages on; another caller, or the same caller in another context, is refused", async () => {
    const first = await list("a");
    expect(first.meta.context).toEqual({ account: "main" });
    const cursor = first.meta.page?.nextCursor as string;
    expect((await list("a", cursor)).error).toBeUndefined();
    expect((await list("b", cursor)).error).toMatchObject({ code: "CURSOR_INVALID" });
    environment.account = "other";
    const there = await list("a", cursor);
    expect(there.error).toMatchObject({ code: "CURSOR_INVALID" });
    expect(there.meta.context).toEqual({ account: "other" });
  });
});

describe("meta.page.nextCursor carries the next page alone on 2.1, and keeps meta.next on 2.0 (ATIP-0028 1.1)", () => {
  const pageOne = async (
    minor: "2.0" | "2.1",
    extraNext?: ReadonlyArray<{
      readonly operation: string;
      readonly arguments: JsonObject;
      readonly reason?: string;
    }>,
  ) => {
    const http = toWebHandler(
      fetchHandler(notesTool({}, { account: "main" }, minor, extraNext), {
        base: "/api",
        authenticate: plain(() => ({ caller: "a" })),
      }),
    );
    const response = await http(new Request("https://notes.example/api/v1/notes"));
    return (await response.json()) as {
      meta: {
        contractVersion: string;
        page?: { nextCursor?: string };
        next?: ReadonlyArray<{ operation: string; arguments: JsonObject; reason?: string }>;
      };
    };
  };

  test("2.0 appends the next-page step to meta.next; 2.1 omits it and keeps handler steps", async () => {
    const v20 = await pageOne("2.0");
    expect(v20.meta.contractVersion).toBe("2.0");
    const cursor20 = v20.meta.page?.nextCursor;
    expect(cursor20).toBeDefined();
    if (cursor20 === undefined) throw new Error("missing nextCursor");
    expect(v20.meta.next).toEqual([
      {
        operation: "notes.list",
        arguments: { cursor: cursor20 },
        reason: "the next page",
      },
    ]);

    const v21 = await pageOne("2.1");
    expect(v21.meta.contractVersion).toBe("2.1");
    expect(v21.meta.page?.nextCursor).toBeDefined();
    expect(v21.meta.next).toBeUndefined();

    const inspect = { operation: "notes.get", arguments: { id: "n1" }, reason: "read first note" };
    const v21WithStep = await pageOne("2.1", [inspect]);
    expect(v21WithStep.meta.page?.nextCursor).toBeDefined();
    expect(v21WithStep.meta.next).toEqual([inspect]);
  });
});

describe("a document that breaks two validation classes is answered by the first (ATIP-0024 1.1 step 2)", () => {
  // examples/core/invalid/input-acme.*-before-*.json: one document per adjacent pair of classes
  const INVALID = new URL("../../../examples/core/invalid/", import.meta.url);
  const expected: Readonly<Record<string, JsonObject>> = {
    "input-acme.members.get.limits-before-id.json": {
      code: "INPUT_TOO_LARGE",
      reason: "TOO_COMPLEX",
      field: "/include/owners/where",
    },
    "input-acme.members.get.id-before-profile.json": {
      code: "INPUT_INVALID",
      reason: "INVALID_VALUE",
      field: "/id",
    },
    "input-acme.members.list.profile-before-max-limit.json": {
      code: "INPUT_INVALID",
      reason: "SORT_NOT_ALLOWED",
      field: "/sort/0",
    },
    "input-acme.members.list.include-fields-before-limit.json": {
      code: "INPUT_INVALID",
      reason: "INVALID_VALUE",
      field: "/include/owners/fields/0",
    },
    "input-acme.members.list.max-limit-before-required.json": {
      code: "INPUT_INVALID",
      reason: "INVALID_VALUE",
      field: "/limit",
    },
    "input-acme.members.list.required-before-unknown.json": {
      code: "INPUT_INVALID",
      reason: "MISSING_ARGUMENT",
      field: "/team",
    },
    "input-acme.members.list.unknown-before-values.json": {
      code: "INPUT_INVALID",
      reason: "UNKNOWN_ARGUMENT",
      field: "/bogus",
    },
  };

  test("every boundary of the examples, on every binding", async () => {
    const boundaries = readdirSync(INVALID).filter(
      (name) => name.startsWith("input-acme.") && name.includes("-before-"),
    );
    expect(boundaries.toSorted()).toEqual(Object.keys(expected).toSorted());
    for (const name of boundaries) {
      const operation = name
        .replace(/^input-acme\./, "")
        .split(".")
        .slice(0, 2)
        .join(".");
      const document = JSON.parse(readFileSync(new URL(name, INVALID), "utf8")) as JsonObject;
      for (const binding of ["cli", "http", "mcp"] as const)
        expect(
          errorOf(
            await Effect.runPromise(acme().handle(binding, { operation, arguments: document })),
          ),
          `${name} on ${binding}`,
        ).toMatchObject(expected[name] as JsonObject);
    }
  });
});

describe("every violation of the class that fails is in details, the first one on top (ATIP-0002 1.1)", () => {
  const refusal = async (document: JsonObject) =>
    errorOf(
      await Effect.runPromise(
        acme().handle("mcp", {
          operation: "members.list",
          arguments: { team: "core", ...document },
        }),
      ),
    ) as JsonObject & { readonly details?: ReadonlyArray<JsonObject> };
  const listed = (error: { readonly details?: ReadonlyArray<JsonObject> }) =>
    error.details?.map(({ code, reason, field, suggestions }) => ({
      code,
      reason,
      field,
      ...(suggestions === undefined ? {} : { suggestions }),
    }));

  test("of where, sort and include in one answer", async () => {
    const error = await refusal({
      where: { nme: { $eq: "Ada" }, name: { $regex: "A", $in: [] }, $and: [{}, { active: "yes" }] },
      sort: ["tags", "name", "-name"],
      include: { boss: {}, owners: { fields: ["emal", "name"], limit: 0, size: 1 } },
    });
    expect(error).toMatchObject({
      code: "INPUT_INVALID",
      reason: "UNKNOWN_FIELD",
      field: "/where/nme",
      expected: ["name", "joinedAt", "profile.timezone", "tags", "active"],
      suggestions: ["name"],
    });
    const at = (reason: string, field: string, ...suggestions: ReadonlyArray<string>) => ({
      code: "INPUT_INVALID",
      reason,
      field,
      ...(suggestions.length === 0 ? {} : { suggestions }),
    });
    expect(listed(error)).toEqual([
      at("UNKNOWN_FIELD", "/where/nme", "name"),
      at("OPERATOR_NOT_ALLOWED", "/where/name/$regex"),
      at("INVALID_VALUE", "/where/name/$in"),
      at("INVALID_VALUE", "/where/$and/0"),
      at("INVALID_VALUE", "/where/$and/1/active"),
      at("SORT_NOT_ALLOWED", "/sort/0"),
      at("INVALID_VALUE", "/sort/2"),
      at("RELATION_NOT_ALLOWED", "/include/boss"),
      at("INVALID_VALUE", "/include/owners/size"),
      at("INVALID_VALUE", "/include/owners/limit"),
      at("INVALID_VALUE", "/include/owners/fields/0", "email"),
    ]);
  });

  test("a value a field with a list of values does not take is answered with the list", async () => {
    const expected = async (where: JsonObject) => (await refusal({ where }))["expected"];
    const zones = ["UTC", "Asia/Seoul", "Europe/Berlin"];
    expect(await expected({ "profile.timezone": "Mars" })).toEqual(zones);
    expect(await expected({ "profile.timezone": { $ne: 3 } })).toEqual(zones);
    expect(await expected({ "profile.timezone": { $in: ["UTC", "Mars"] } })).toEqual(zones);
    expect(await expected({ "profile.timezone": { $exists: "yes" } })).toBeUndefined();
    expect(await expected({ name: 3 })).toBeUndefined();
  });

  test("an operator is near another by its word, not by the $ of all", async () => {
    const suggested = async (where: JsonObject) => (await refusal({ where }))["suggestions"];
    expect(await suggested({ name: { eq: "Ada" } })).toEqual(["$eq"]);
    expect(await suggested({ name: { $contain: "Ada" } })).toEqual(["$contains"]);
    expect(await suggested({ name: { $lt: "Ada" } })).toBeUndefined();
    expect(await suggested({ $nand: [{ name: "Ada" }] })).toEqual(["$and"]);
  });

  test("a query with one violation has no details", async () => {
    const error = await refusal({ sort: ["nam"] });
    expect(error).toMatchObject({
      reason: "SORT_NOT_ALLOWED",
      field: "/sort/0",
      suggestions: ["name"],
    });
    expect(error.details).toBeUndefined();
  });

  test("both page sizes over their limits are named", async () => {
    const error = await refusal({ limit: 500, include: { owners: { limit: 21 } } });
    expect(error.details?.map(({ field }) => field)).toEqual(["/limit", "/include/owners/limit"]);
  });

  test("an unknown argument names the nearest declared one, and none when nothing is near", async () => {
    expect(await refusal({ limt: 5 })).toMatchObject({
      reason: "UNKNOWN_ARGUMENT",
      field: "/limt",
      suggestions: ["limit"],
    });
    expect((await refusal({ bogus: 1 }))["suggestions"]).toBeUndefined();
    expect((await refusal({ x: 1 }))["suggestions"]).toBeUndefined();
  });

  test("a missing argument lists every declared one, alone or beside another problem", async () => {
    const missing = async (document: JsonObject) =>
      errorOf(
        await Effect.runPromise(
          acme().handle("http", { operation: "members.list", arguments: document }),
        ),
      );
    const declared = acme().catalog("http").operations.get("members.list")?.arguments;
    const expected = declared?.map((argument) => argument.name) as ReadonlyArray<string>;
    for (const document of [{}, { bogus: 1 }])
      expect(await missing(document)).toMatchObject({
        reason: "MISSING_ARGUMENT",
        field: "/team",
        expected: [...expected],
      });
  });

  test("a refusal of several arguments lists the declared ones once, and each item still says what is near", async () => {
    const error = errorOf(
      await Effect.runPromise(
        acme().handle("http", { operation: "members.list", arguments: { limt: 1 } }),
      ),
    );
    expect(error).toEqual(
      expect.objectContaining({
        expected: expect.arrayContaining(["team", "limit"]),
        details: [
          {
            code: "INPUT_INVALID",
            reason: "MISSING_ARGUMENT",
            message: "team is required",
            field: "/team",
          },
          {
            code: "INPUT_INVALID",
            reason: "UNKNOWN_ARGUMENT",
            message: "an argument the operation does not declare",
            field: "/limt",
            suggestions: ["limit"],
          },
        ],
      }),
    );
  });
});

describe("the package's own search ranking (ATIP-0026 1.1: the ranking is the tool's choice)", () => {
  const tool = defineTool({
    name: "notes",
    version: "1.0.0",
    level: "L1",
    surface: "v1",
    collections: [
      defineCollection({ collection: "notes", summary: "Notes: create, delete, list" }),
    ],
    operations: [
      defineOperation(
        {
          operation: "notes.create",
          summary: "Add a note",
          effect: "write",
          idempotency: "appends",
          input: z.object({}),
          outputs: [report("Done", z.object({ id: z.string() }))],
          examples: [{}],
        },
        () => Effect.succeed({ id: "n1" }),
      ),
      defineOperation(
        {
          operation: "notes.delete",
          summary: "Delete a note",
          effect: "write",
          idempotency: "replay-safe",
          input: z.object({ id: reserved.id }),
          outputs: [report("Done", z.object({}))],
          examples: [{ id: "n1" }],
        },
        () => Effect.succeed({}),
      ),
      defineOperation(
        {
          operation: "notes.list",
          summary: "List the notes",
          effect: "read",
          input: z.object({}),
          outputs: [report("Done", z.object({}))],
          examples: [{}],
        },
        () => Effect.succeed({}),
      ),
    ],
  });
  const search = async (query: string) => {
    const answered = await Effect.runPromise(
      tool.handle("cli", {
        operation: "schema",
        arguments: { search: query },
      }),
    );
    const data = (answered.kind === "envelope" ? answered.envelope["data"] : {}) as {
      operations: ReadonlyArray<JsonObject>;
    };
    return data.operations.map((entry) => entry["operation"]);
  };

  test("it answers the operations whose summary and id cover the most words of the task", async () => {
    expect(await search("delete a note")).toEqual(["notes.delete"]);
  });

  test("operations that tie are answered in the order the tool declares them; no match is an empty answer", async () => {
    expect(await search("notes")).toEqual(["notes.create", "notes.delete", "notes.list"]);
    expect(await search("deploy")).toEqual([]);
  });

  test("the words of the collection's summary count for each of its operations", async () => {
    const list = (id: string) =>
      defineOperation(
        {
          operation: id,
          summary: "Show them",
          effect: "read",
          input: z.object({}),
          outputs: [report("Done", z.object({}))],
          examples: [{}],
        },
        () => Effect.succeed({}),
      );
    const tool = defineTool({
      name: "desk",
      version: "1.0.0",
      level: "L1",
      surface: "v1",
      collections: [
        defineCollection({ collection: "notes", summary: "Notes" }),
        defineCollection({ collection: "tickets", summary: "Customer complaints" }),
      ],
      operations: [list("notes.list"), list("tickets.list")],
    });
    const answered = await Effect.runPromise(
      tool.handle("cli", { operation: "schema", arguments: { search: "complaints" } }),
    );
    const data = (answered.kind === "envelope" ? answered.envelope["data"] : {}) as JsonObject;
    expect(data["operations"]).toEqual([expect.objectContaining({ operation: "tickets.list" })]);
  });

  test("a task and a summary in one language meet whatever its script (#288)", async () => {
    const mail = (id: string, summary: string) =>
      defineOperation(
        {
          operation: id,
          summary,
          effect: "read",
          on: "collection",
          input: z.object({}),
          outputs: [report("Done", z.object({}))],
          examples: [{}],
        },
        () => Effect.succeed({}),
      );
    const tool = defineTool({
      name: "post",
      version: "1.0.0",
      level: "L1",
      surface: "v1",
      collections: [defineCollection({ collection: "mail", summary: "Mail" })],
      operations: [
        mail("mail.search", "메일에서 답장을 찾는다"),
        mail("mail.inbox", "Lire les messages reçus"),
      ],
    });
    const found = async (query: string) => {
      const answered = await Effect.runPromise(
        tool.handle("cli", {
          operation: "schema",
          arguments: { search: query },
        }),
      );
      const data = (answered.kind === "envelope" ? answered.envelope["data"] : {}) as JsonObject;
      return (data["operations"] as ReadonlyArray<JsonObject>).map((entry) => entry["operation"]);
    };
    expect(await found("답장")).toEqual(["mail.search"]);
    expect(await found("메일 답장")).toEqual(["mail.search"]);
    expect(await found("reçus")).toEqual(["mail.inbox"]);
    expect(await found("달력")).toEqual([]);
  });
});

test("a step that lacks the id or parent its path needs is not rendered (ATIP-0037 4 step 1)", () => {
  const catalog = acme().catalog("http");
  expect(() => renderHttpStep(catalog, { operation: "members.get", arguments: {} })).toThrow(
    "ATIP-0037 4 step 1",
  );
  expect(() => renderHttpStep(catalog, { operation: "comments.list", arguments: {} })).toThrow(
    "ATIP-0037 4 step 1",
  );
});

describe("the MCP answer to `schema` without arguments leaves out the operations of collections (ATIP-0022 3.1)", () => {
  const read = (operation: string, on?: "collection") =>
    defineOperation(
      {
        operation,
        summary: `Read ${operation}`,
        effect: "read",
        ...(on === undefined ? {} : { on }),
        input: z.object({}),
        outputs: [report("Done", z.object({}))],
        examples: [{}],
      },
      () => Effect.succeed({}),
    );
  const tool = defineTool({
    name: "desk",
    version: "1.0.0",
    level: "L1",
    surface: "v1",
    collections: [
      defineCollection({ collection: "tickets", summary: "Tickets" }),
      defineCollection({ collection: "notes", summary: "Notes" }),
    ],
    operations: [read("status"), read("notes.list"), read("tickets.list")],
  });
  const schema = async (
    of: typeof tool,
    binding: "cli" | "http" | "mcp",
    args: JsonObject = {},
  ) => {
    const answered = await Effect.runPromise(
      of.handle(binding, { operation: "schema", arguments: args }),
    );
    if (answered.kind !== "envelope") throw new Error(answered.kind);
    const data = answered.envelope["data"] as {
      operations: ReadonlyArray<JsonObject>;
      collections?: ReadonlyArray<JsonObject>;
    };
    return {
      ids: data.operations.map((entry) => entry["operation"]),
      collections: data.collections?.map((summary) => summary["collection"]),
      next: (answered.envelope["meta"] as JsonObject)["next"],
    };
  };

  test("it keeps the root operations and every collection, with the step to the first one", async () => {
    expect(await schema(tool, "mcp")).toEqual({
      ids: ["status", "schema"],
      collections: ["tickets", "notes"],
      next: [
        {
          operation: "schema",
          arguments: { collection: "tickets" },
          reason: "a collection's operations are listed by its name",
        },
      ],
    });
  });

  test("without groups CLI and HTTP answer the whole tree without a step", async () => {
    for (const binding of ["cli", "http"] as const) {
      const whole = await schema(tool, binding);
      expect(whole.ids).toEqual(["status", "notes.list", "tickets.list", "schema"]);
      expect(whole.next).toBeUndefined();
    }
  });

  test("a tool with groups answers short on every binding, with the same step", async () => {
    const grouped = defineTool({
      name: "desk",
      version: "1.0.0",
      level: "L1",
      surface: "v1",
      collections: [defineCollection({ collection: "tickets", summary: "Tickets" })],
      groups: [{ group: "work", summary: "Work", collections: ["tickets"] }],
      operations: [read("status"), read("tickets.list")],
    });
    for (const binding of ["cli", "http", "mcp"] as const) {
      const short = await schema(grouped, binding);
      expect(short.ids).toEqual(["status", "schema"]);
      expect(short.collections).toEqual(["tickets"]);
      expect(short.next).toMatchObject([{ arguments: { collection: "tickets" } }]);
    }
    expect((await schema(grouped, "cli", { search: "tickets" })).ids).toEqual(["tickets.list"]);
  });

  test("a collection asked by name lists its operations, and search answers entries of collections", async () => {
    expect((await schema(tool, "mcp", { collection: "tickets" })).ids).toEqual(["tickets.list"]);
    expect((await schema(tool, "mcp", { search: "tickets" })).ids).toEqual(["tickets.list"]);
  });

  test("a catalog without a collection answers whole and has no step", async () => {
    const flat = defineTool({
      name: "desk",
      version: "1.0.0",
      level: "L1",
      surface: "v1",
      operations: [read("status")],
    });
    expect(await schema(flat, "mcp")).toEqual({
      ids: ["status", "schema"],
      collections: undefined,
      next: undefined,
    });
  });
});

describe("the id of an operation on one item is required, whoever declares it (ATIP-0018 1.5, ATIP-0019 4.1)", () => {
  const tool = (id: z.ZodType) =>
    defineTool({
      name: "notes",
      version: "1.0.0",
      level: "L1",
      surface: "v1",
      collections: [defineCollection({ collection: "notes", summary: "Notes: get" })],
      operations: [
        defineOperation(
          {
            operation: "notes.get",
            summary: "Show a note",
            effect: "read",
            input: z.object({ id }),
            outputs: [report("Note", z.object({ id: z.string() }))],
            examples: [{ id: "n1" }],
          },
          ({ input }) => Effect.succeed({ id: String(input["id"]) }),
        ),
      ],
    });

  test("a shared argument named id that is optional is refused when the tool is defined", () => {
    expect(() => tool(sharedArgument("id", z.string().optional().describe("Which note")))).toThrow(
      /notes\.get: the argument id of an operation on one item is required/,
    );
  });

  test("the reserved id and a required shared id are accepted", () => {
    expect(() => tool(reserved.id)).not.toThrow();
    expect(() => tool(sharedArgument("id", z.string().describe("Which note")))).not.toThrow();
  });
});

describe("an operation that takes no arguments refuses an unknown one without an empty expected (ATIP-0002 2)", () => {
  test("the error carries no expected, which the envelope schema requires non-empty", async () => {
    const error = errorOf(
      await Effect.runPromise(
        acme().handle("cli", { operation: "quota.get", arguments: { bogusXyz: 1 } }),
      ),
    );
    expect(error).toMatchObject({ code: "INPUT_INVALID", reason: "UNKNOWN_ARGUMENT" });
    expect(error).not.toHaveProperty("expected");
  });
});
