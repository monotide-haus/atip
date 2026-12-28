/** What the generator's tests read: the reference tool served in memory, and catalogs written for one shape. */
import { mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Decode } from "../../src/client/index.ts";
import { CatalogError, readCatalog, type SavedCatalog } from "../../src/generate/index.ts";
import { fetchHandler, toWebHandler } from "../../src/index.ts";
import type { Json, JsonObject } from "../../src/json.ts";
import { acme } from "../acme.ts";
import { newWorld } from "../acme-common.ts";

/** The reference tool under `/api`, without a credential. */
export const acmeHandler = () => toWebHandler(fetchHandler(acme(newWorld()), { base: "/api" }));

export const readAcme = (): Promise<SavedCatalog> =>
  readCatalog({ url: "http://acme.test/api/v1", fetch: acmeHandler() });

/** Where the generated decoders take Effect from when a test loads them from a folder of its own. */
export const EFFECT = Bun.resolveSync("effect", import.meta.dir);

/** `decode` of the text `decoderSource` printed, loaded as an app loads the file; `effect` is what it imports. */
export const loadDecoders = async (source: string, effect: string = EFFECT): Promise<Decode> => {
  const directory = await mkdtemp(join(tmpdir(), "atip-decoders-"));
  try {
    const path = join(directory, "decoders.ts");
    await writeFile(path, source.replace('from "effect";', `from ${JSON.stringify(effect)};`));
    // dynamic: the module is the file written above
    return ((await import(path)) as { readonly decode: Decode }).decode;
  } finally {
    await rm(directory, { recursive: true, force: true });
  }
};

interface Written {
  readonly data?: Json;
  readonly input?: JsonObject;
  readonly summary?: string;
}

/** A saved catalog of writes, each with the given input and data, and the `components` they refer to. */
export const catalogOf = (
  operations: Readonly<Record<string, Written>>,
  components: JsonObject = {},
): SavedCatalog => ({
  openapi: {
    openapi: "3.2.1",
    info: { title: "written", version: "1.0.0", "x-atip": { contract: "atip/2" } },
    paths: Object.fromEntries(
      Object.entries(operations).map(([id, written]) => [
        `/v1/${id.replace(".", "/")}`,
        {
          post: {
            operationId: id,
            summary: written.summary ?? id,
            "x-atip-effect": "write",
            parameters: [],
            requestBody: {
              required: true,
              content: {
                "application/json": {
                  schema: written.input ?? { type: "object", additionalProperties: false },
                },
              },
            },
            responses: {
              "200": {
                content: {
                  "application/json": {
                    schema: { type: "object", properties: { data: written.data ?? true } },
                  },
                },
              },
            },
          },
        },
      ]),
    ),
    components: { schemas: components },
  },
  operations: Object.keys(operations).map((operation) => ({
    kind: "operation",
    operation,
    input: {},
  })),
});

/** The `CatalogError` `run` is refused with. */
export const refusal = async (run: () => unknown): Promise<CatalogError> => {
  try {
    await run();
  } catch (error) {
    if (error instanceof CatalogError) return error;
    throw error;
  }
  throw new Error("it was not refused");
};
