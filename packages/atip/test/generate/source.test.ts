/**
 * `readCatalog`, `parseCatalog`, `clientSource` and `decoderSource` (brief F1 to F3): what a server serves, or a saved
 * file, gives the one client file and the one decoder file, always the same bytes, and everything that is no such catalog
 * is refused by name. The types of the files are checked in types.test.ts, their verdicts in decoders.test.ts.
 */
import { describe, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { Effect } from "effect";
import { z } from "zod";
import {
  clientSource,
  decoderSource,
  parseCatalog,
  readCatalog,
} from "../../src/generate/index.ts";
import {
  defineOperation,
  defineTool,
  fetchHandler,
  toWebHandler,
  report,
} from "../../src/index.ts";
import type { JsonObject } from "../../src/json.ts";
import { acme } from "../acme.ts";
import { newWorld } from "../acme-common.ts";
import { acmeHandler, catalogOf, readAcme, refusal } from "./support.ts";
import { plain } from "../support.ts";

const EXAMPLES = new URL("../../../../examples/", import.meta.url);
const example = (path: string) => JSON.parse(readFileSync(new URL(path, EXAMPLES), "utf8"));

describe("F1: one file for every operation", () => {
  test("the reference tool's client has 25 functions, one for each operation", async () => {
    const catalog = await readAcme();
    const source = clientSource(catalog);
    const operations = catalog.operations.map((document) => document["operation"] as string);
    expect(operations).toHaveLength(25);
    expect(source.match(/^ +\w+\(input\??: /gm)).toHaveLength(25);
    // a read the document lists twice, as `x` and `x.get`, has one row, by the id `schema` knows
    expect([...source.matchAll(/^  "([^"]+)": \[/gm)].map((row) => row[1])).toEqual(operations);
  });

  test("a row ends in the majors of its outputs, and that of `schema` in the contract's", async () => {
    const catalog = structuredClone(await readAcme());
    const written = catalog.operations.find((one) => one["operation"] === "members.get");
    const [output] = (written as { outputs: Array<{ schemaVersion?: string }> }).outputs;
    output!.schemaVersion = "3.1";
    const source = clientSource(catalog);
    expect(source).toMatch(/^  "members\.get": \[.*, \[3\]\],$/m);
    expect(source).toMatch(/^  "schema": \[.*, \[2\]\],$/m);
    expect(source).toMatch(/^  "members\.create": \[.*, \[1\]\],$/m);
  });

  test("a saved file and the running server give the same bytes", async () => {
    const server = Bun.serve({ hostname: "127.0.0.1", port: 0, fetch: acmeHandler() });
    try {
      const catalog = await readCatalog({ url: `${server.url.origin}/api/v1` });
      const saved = parseCatalog(JSON.parse(JSON.stringify(catalog)));
      expect(clientSource(saved)).toBe(clientSource(await readAcme()));
      expect(decoderSource(saved)).toBe(decoderSource(await readAcme()));
    } finally {
      await server.stop(true);
    }
  });

  test("a source that is no atip/2 catalog is refused", async () => {
    const plain = { openapi: "3.2.1", info: { title: "x", version: "1" }, paths: {} };
    const later = {
      ...plain,
      info: { ...plain.info, "x-atip": { contract: "atip/3" } },
      components: { schemas: {} },
    };
    for (const value of [null, plain, { openapi: plain, operations: [] }])
      expect((await refusal(() => parseCatalog(value))).code).toBe("CATALOG_INVALID");
    for (const body of [JSON.stringify(plain), JSON.stringify(later), "<html></html>"]) {
      const read = () =>
        readCatalog({ url: "http://other.test/v1", fetch: async () => new Response(body) });
      expect((await refusal(read)).code).toBe("CATALOG_INVALID");
    }
  });

  test("a $ref that leads nowhere is refused with the operation's name", async () => {
    const catalog = structuredClone(await readAcme());
    const components = catalog.openapi["components"] as { schemas: Record<string, unknown> };
    delete components.schemas["members.get.Member"];
    const error = await refusal(() => clientSource(catalog));
    expect(error).toMatchObject({ code: "CATALOG_INVALID", operation: "members.get" });
    expect(error.message).toContain("members.get.Member");
  });

  test("a shape the printer does not know is refused, never typed as Json", async () => {
    for (const data of [
      { type: "file" },
      { $dynamicRef: "#node" },
      { type: "string", nullable: true },
      { unheardOf: ["a"] },
      { type: "array", items: [{ type: "string" }] },
    ]) {
      const error = await refusal(() => clientSource(catalogOf({ "files.get": { data } })));
      expect(error).toMatchObject({ code: "CATALOG_INVALID", operation: "files.get" });
    }
  });

  test("a schema that has a type but no decoder is refused with the operation's name", async () => {
    const object = { type: "object", properties: { a: { type: "string" } } };
    for (const data of [
      { allOf: [object, { type: "object", required: ["b"] }] },
      { type: "object", allOf: [object] },
      { $ref: "#/components/schemas/files.get.Named", properties: { b: { type: "string" } } },
      { type: "object", patternProperties: { "(": {} } },
    ]) {
      const catalog = catalogOf({ "files.get": { data } }, { "files.get.Named": object });
      expect(() => clientSource(catalog)).not.toThrow();
      const error = await refusal(() => decoderSource(catalog));
      expect(error).toMatchObject({ code: "CATALOG_INVALID", operation: "files.get" });
    }
    for (const data of [{ type: "file" }, { $ref: "#/components/schemas/files.get.Nowhere" }]) {
      const error = await refusal(() => decoderSource(catalogOf({ "files.get": { data } })));
      expect(error).toMatchObject({ code: "CATALOG_INVALID", operation: "files.get" });
    }
  });

  test("a string with two patterns under allOf has a decoder", () => {
    const data = { type: "string", allOf: [{ pattern: "^a" }, { pattern: "b$" }] };
    expect(() => decoderSource(catalogOf({ "files.get": { data } }))).not.toThrow();
  });
});

describe("F1: a server in Rust", () => {
  const openapi = example("http/openapi.json").exchanges[0].response.body as JsonObject;
  /** A server that answers the recorded documents, which the Rust crate serves too. */
  const recorded = async (request: Request): Promise<Response> => {
    if (request.url.endsWith("/openapi.json")) return Response.json(openapi);
    const { operation } = (await request.json()) as { operation: string };
    return Response.json(example(`core/schema-operation-acme.${operation}.json`));
  };

  test("the recorded documents give the client of the TypeScript reference tool", async () => {
    const catalog = await readCatalog({ url: "http://acme.test/api/v1", fetch: recorded });
    expect(clientSource(catalog)).toBe(clientSource(await readAcme()));
    expect(decoderSource(catalog)).toBe(decoderSource(await readAcme()));
  });

  test("an operation without a document is refused by name", async () => {
    const catalog = await readAcme();
    const operations = catalog.operations.filter(
      (document) => document["operation"] !== "members.find",
    );
    const error = await refusal(() => parseCatalog({ openapi: catalog.openapi, operations }));
    expect(error).toMatchObject({ code: "CATALOG_INVALID", operation: "members.find" });
  });
});

describe("F2: reading a server", () => {
  test("fetchHandler as fetch is asked as over a network, a few requests at a time", async () => {
    const handler = acmeHandler();
    const asked: Array<string> = [];
    let open = 0;
    let most = 0;
    const catalog = await readCatalog({
      url: "http://acme.test/api/v1/",
      fetch: async (request) => {
        asked.push(`${request.method} ${new URL(request.url).pathname}`);
        most = Math.max(most, ++open);
        const response = await handler(request);
        open--;
        return response;
      },
    });
    // the OpenAPI document and one document for each of the 25 operations
    expect(asked).toEqual([
      "GET /api/v1/openapi.json",
      ...Array.from({ length: 25 }, () => "QUERY /api/v1/schema"),
    ]);
    expect(most).toBeLessThanOrEqual(8);
    const ids = catalog.operations.map((document) => document["operation"] as string);
    expect(ids).toEqual([...ids].sort());
  });

  test("a handler that hides an operation stops the reading with its name", async () => {
    const handler = acmeHandler();
    const hiding = async (request: Request): Promise<Response> => {
      if (request.method !== "QUERY") return handler(request);
      const body = (await request.clone().json()) as { operation: string };
      if (body.operation !== "members.prune") return handler(request);
      // what the server answers for an operation the caller does not see
      return handler(
        new Request(request.url, {
          method: "QUERY",
          headers: request.headers,
          body: JSON.stringify({ operation: "members.unseen" }),
        }),
      );
    };
    const error = await refusal(() =>
      readCatalog({ url: "http://acme.test/api/v1", fetch: hiding }),
    );
    expect(error).toMatchObject({ code: "CATALOG_INVALID", operation: "members.prune" });
  });

  test("a closed server is read with its credential and refuses without it", async () => {
    const closed = toWebHandler(
      fetchHandler(acme(newWorld()), {
        authenticate: plain((request) => {
          const presented = request.headers.get("authorization");
          if (presented === "Bearer right") return { caller: "example" };
          const message = "not a credential of acme";
          return presented === null
            ? { missing: { message, reason: "MISSING" } }
            : { refused: { message, reason: "INVALID" } };
        }),
      }),
    );
    const read = (headers?: Record<string, string>) => () =>
      readCatalog({
        url: "http://acme.test/v1",
        fetch: closed,
        ...(headers === undefined ? {} : { headers }),
      });
    expect((await read({ authorization: "Bearer right" })()).operations).toHaveLength(25);
    expect((await refusal(read())).code).toBe("CREDENTIAL_REQUIRED");
    const wrong = await refusal(read({ authorization: "Bearer guessed-secret" }));
    expect(wrong.code).toBe("CREDENTIAL_REQUIRED");
    expect(`${wrong.message}\n${wrong.stack}`).not.toContain("guessed-secret");
  });

  test("no answer is SERVER_UNAVAILABLE, and quotes no header", async () => {
    const failures = [
      // what `fetch` throws may name the header it could not send
      () =>
        readCatalog({
          url: "http://acme.test/v1",
          headers: { authorization: "Bearer hidden-secret" },
          fetch: async (request) => {
            throw new Error(`cannot send ${request.headers.get("authorization")}`);
          },
        }),
      // a value no header can hold
      () =>
        readCatalog({
          url: "http://acme.test/v1",
          headers: { authorization: "Bearer hidden-secret\n\u0000" },
          fetch: acmeHandler(),
        }),
    ];
    for (const run of failures) {
      const error = await refusal(run);
      expect(error.code).toBe("SERVER_UNAVAILABLE");
      expect(error.cause).toBeUndefined();
      expect(`${error.message}\n${error.stack}`).not.toContain("hidden-secret");
    }
  });
});

/** A small tool, declared in one order or the other. */
const notes = (version: string, reversed: boolean) => {
  const operations = [
    defineOperation(
      {
        operation: "find-notes",
        summary: "Find notes",
        effect: "read",
        input: z.object({
          word: z.string().describe("A word of the note"),
          order: z.enum(["old", "new"]).optional().describe("Which come first"),
        }),
        outputs: [report("Found", z.object({ titles: z.array(z.string()), more: z.boolean() }))],
        examples: [{ word: "a" }],
      },
      () => Effect.succeed({ titles: [], more: false }),
    ),
    defineOperation(
      {
        operation: "ping",
        summary: "Answer pong",
        effect: "read",
        input: z.object({}),
        outputs: [report("Pong", z.object({}))],
        examples: [{}],
      },
      () => Effect.succeed({}),
    ),
  ];
  return defineTool({
    name: "notes",
    version,
    level: "L1",
    surface: "v1",
    operations: reversed ? operations.toReversed() : operations,
  });
};

describe("F3: the same catalog, the same bytes", () => {
  const sourceOf = async (version: string, reversed: boolean) => {
    const catalog = await readCatalog({
      url: "http://notes.test/v1",
      fetch: toWebHandler(fetchHandler(notes(version, reversed))),
    });
    return [clientSource(catalog), decoderSource(catalog)];
  };

  test("another toolVersion or order of the declarations changes no byte", async () => {
    const sources = await sourceOf("1.0.0", false);
    expect(await sourceOf("1.0.0", false)).toEqual(sources);
    expect(await sourceOf("2.3.4", true)).toEqual(sources);
  });

  test("two ids that meet in one name are refused, never numbered", async () => {
    const members = await refusal(() => clientSource(catalogOf({ "a-1.get": {}, "a1.get": {} })));
    expect(members).toMatchObject({ code: "CATALOG_INVALID", operation: "a1.get" });
    expect(members.message).toContain("a-1.get");
    const rootAndCollection = catalogOf({ build: {}, "build.start": {} });
    expect((await refusal(() => clientSource(rootAndCollection))).operation).toBe("build.start");
  });

  test("two types that meet in one name are refused", async () => {
    const error = await refusal(() => clientSource(catalogOf({ "a-b.c": {}, "a.b-c": {} })));
    expect(error).toMatchObject({ code: "CATALOG_INVALID", operation: "a.b-c" });
    const taken = catalogOf(
      { "pages.get": { data: { $ref: "#/components/schemas/pages.get-Input" } } },
      { "pages.get-Input": { type: "string" } },
    );
    expect((await refusal(() => clientSource(taken))).operation).toBe("pages.get");
  });

  test("a root operation `then` is refused; a collection's verb is not", async () => {
    const error = await refusal(() =>
      clientSource(catalogOf(Object.fromEntries(new Map<string, JsonObject>([["then", {}]])))),
    );
    expect(error).toMatchObject({ code: "CATALOG_INVALID", operation: "then" });
    expect(clientSource(catalogOf({ "steps.then": {} }))).toContain("    then(input?: ");
  });
});
