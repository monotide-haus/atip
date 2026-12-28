/**
 * The reference tool served for the client's tests, and its client as the generator makes it: the catalog read from the
 * handler in memory (brief F2), the file written beside nothing else and imported.
 */
import { mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { clientSource, readCatalog } from "../../src/generate/index.ts";
import { fetchHandler, toWebHandler } from "../../src/index.ts";
import { newWorld } from "../acme-common.ts";
import { acme } from "../acme.ts";
import { type CreateClient, TOKEN } from "./hand.ts";
import { plain } from "../support.ts";

/** `acme` behind its HTTP binding, as test/serve.ts serves it, with a fresh world. */
export const acmeHandler = () =>
  toWebHandler(
    fetchHandler(acme(newWorld()), {
      base: "/api",
      open: ["schema", "skills.list", "skills.get"],
      challenge: 'Bearer realm="acme"',
      authenticate: plain((request) => {
        const presented = request.headers.get("authorization");
        if (presented === null)
          return { missing: { message: "the request has no credential", reason: "MISSING" } };
        return presented === TOKEN
          ? { caller: "example" }
          : { refused: { message: "the credential is not one acme issued", reason: "INVALID" } };
      }),
    }),
  );

/** A fresh `acme` on a free port of the loopback interface. */
export const serveAcme = () => {
  const server = Bun.serve({ hostname: "127.0.0.1", port: 0, fetch: acmeHandler() });
  return { baseUrl: `http://127.0.0.1:${server.port}/api`, stop: () => server.stop(true) };
};

export interface GeneratedClient {
  /** The generated file. */
  readonly path: string;
  readonly createClient: CreateClient;
  remove(): Promise<void>;
}

/** The catalog of `acme`, read from the handler in memory. */
export const acmeCatalog = () =>
  readCatalog({
    url: "https://acme.example/api/v1",
    fetch: acmeHandler(),
    headers: { authorization: TOKEN },
  });

/** The client of `acme`, in a file of its own that imports the runtime's sources. */
export const generateAcmeClient = async (): Promise<GeneratedClient> => {
  const source = clientSource(await acmeCatalog());
  const directory = await mkdtemp(join(tmpdir(), "atip-client-"));
  const path = join(directory, "client.ts");
  const runtime = JSON.stringify(join(import.meta.dir, "../../src/client/index.ts"));
  await writeFile(path, source.replaceAll('"@monotide/atip/client"', runtime));
  // dynamic: the module is the file written above
  const { createClient } = (await import(path)) as Pick<GeneratedClient, "createClient">;
  return { path, createClient, remove: () => rm(directory, { recursive: true, force: true }) };
};
