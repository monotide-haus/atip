/** What the generator's tests read: the reference tool served in memory, and catalogs written for one shape. */
import { CatalogError, readCatalog, type SavedCatalog } from "../../src/generate/index.ts";
import { fetchHandler } from "../../src/index.ts";
import type { Json, JsonObject } from "../../src/json.ts";
import { acme } from "../acme.ts";
import { newWorld } from "../acme-common.ts";

/** The reference tool under `/api`, without a credential. */
export const acmeHandler = () => fetchHandler(acme(newWorld()), { base: "/api" });

export const readAcme = (): Promise<SavedCatalog> =>
  readCatalog({ url: "http://acme.test/api/v1", fetch: acmeHandler() });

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
