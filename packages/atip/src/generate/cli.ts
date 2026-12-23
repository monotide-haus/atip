#!/usr/bin/env node
/**
 * `atip-client`: the typed client of an atip/2 server, as an atip/2 tool of this package. `generate` writes the client
 * from a server or a saved catalog, or with `--check` compares a committed one with it; `pull` saves the catalog.
 *
 * Exit status follows from each code's condition (ATIP-0011 1.1, ATIP-0002 2.2): `CLIENT_FAILED` ran and exits 1; the
 * other codes refuse and exit 2. A refusal leaves the output file as it was.
 *
 * What `--check` names: an operation is its row of the route table, its member of `Client` with the doc comment, and
 * every type these name, directly or through another. It is added or removed with its row, and changed when any of that
 * differs, so a change of a shared type names every operation that reaches it. A difference outside all operations
 * (a hand edit) is named by its first line.
 */
import { readFile, rename, rm, writeFile } from "node:fs/promises";
import { createRequire } from "node:module";
import { Effect } from "effect";
import { z } from "zod";
import { runCli } from "../cli.ts";
import { camel } from "../client/camel.ts";
import {
  CoreErrors,
  type CoreFailure,
  defineError,
  type FailureOf,
  ToolFailure,
} from "../codes.ts";
import { isJsonObject } from "../json.ts";
import { defineOperation, report } from "../operation.ts";
import { defineTool } from "../tool.ts";
import { pathArgument } from "../zod.ts";
import {
  CatalogError,
  clientSource,
  parseCatalog,
  readCatalog,
  type SavedCatalog,
} from "./index.ts";

const ClientFailed = defineError({
  code: "CLIENT_FAILED",
  meaning: "The client file is not what the catalog gives",
  fix: "Generate the client again without --check",
  verdict: true,
});
const ServerUnavailable = defineError({
  code: "SERVER_UNAVAILABLE",
  meaning: "The server does not answer",
  fix: "Check the address, and repeat when the server runs",
});
const CredentialRequired = defineError({
  code: "CREDENTIAL_REQUIRED",
  meaning: "The server asks for a credential, or the variable that should hold it is not set",
  fix: "Name the environment variable that holds the Authorization value with --credential-env",
});
const CatalogInvalid = defineError({
  code: "CATALOG_INVALID",
  meaning: "The source is no atip/2 catalog that a client can be made from",
  fix: "Fix what the message names, or give another source",
});

/** The refusals of reading a catalog, by the code `CatalogError` gives them. */
const REFUSALS = {
  SERVER_UNAVAILABLE: ServerUnavailable,
  CREDENTIAL_REQUIRED: CredentialRequired,
  CATALOG_INVALID: CatalogInvalid,
} as const;
const READ_ERRORS = [ServerUnavailable, CredentialRequired, CatalogInvalid] as const;
type ReadFailure = FailureOf<(typeof READ_ERRORS)[number]> | CoreFailure;

/** The handler of `work`: a refusal it throws is the operation's failure, anything else it throws is a defect. */
const attempt = <A>(work: () => Promise<A>): Effect.Effect<A, ReadFailure> =>
  Effect.tryPromise({ try: work, catch: (error) => error }).pipe(
    Effect.catch((error) => {
      if (error instanceof CatalogError)
        return Effect.fail<ReadFailure>(REFUSALS[error.code].make({ message: error.message }));
      return error instanceof ToolFailure ? Effect.fail(error as ReadFailure) : Effect.die(error);
    }),
  );

/** The `Authorization` value in the variable `name`; no message, output or file holds it. */
const credential = (name: string | undefined): string | undefined => {
  if (name === undefined) return undefined;
  // as `Headers` sends it
  const value = process.env[name]?.trim();
  if (value === undefined || value === "")
    throw CredentialRequired.make({
      message: `the environment variable ${name}, which --credential-env names, is not set`,
      field: "/credentialEnv",
    });
  return value;
};

/** A source that is an address; any other is a saved file. `[/]`, since `source` writes a bare one `\/`, no escape of I-Regexp. */
const ADDRESS = /^https?:[/]{2}[!-~]+$/;

const load = async (source: string, secret: string | undefined): Promise<SavedCatalog> => {
  if (ADDRESS.test(source))
    return readCatalog({
      url: source,
      ...(secret === undefined ? {} : { headers: { authorization: secret } }),
    });
  let value: unknown;
  try {
    value = JSON.parse(await readFile(source, "utf8"));
  } catch {
    throw CatalogInvalid.make({
      message: `${source} is no saved catalog: it cannot be read as JSON`,
    });
  }
  return parseCatalog(value);
};

/** Writes `text` to a file beside `out`, then renames it over `out`: the old file or the new one, never a part. */
const save = async (out: string, text: string, secret: string | undefined): Promise<void> => {
  // a server may echo what it was sent
  if (secret !== undefined && text.includes(secret))
    throw CatalogInvalid.make({
      message: `the catalog holds the value of the credential; ${out} is not written`,
    });
  const temporary = `${out}.${process.pid}.tmp`;
  try {
    await writeFile(temporary, text);
    await rename(temporary, out);
  } catch (error) {
    // the write is what failed, and is what is reported
    await rm(temporary, { force: true }).catch(() => {});
    throw CoreErrors.INPUT_INVALID.make({
      message: `cannot write ${out} (${(error as NodeJS.ErrnoException).code ?? "unknown error"})`,
      field: "/out",
    });
  }
};

/** The text of `out`; `undefined` when there is no such file. */
const committedText = async (out: string): Promise<string | undefined> => {
  try {
    return await readFile(out, "utf8");
  } catch (error) {
    const { code } = error as NodeJS.ErrnoException;
    if (code === "ENOENT") return undefined;
    throw CoreErrors.INPUT_INVALID.make({
      message: `cannot read ${out} (${code ?? "unknown error"})`,
      field: "/out",
    });
  }
};

// the forms `clientSource` prints, one line each
const DECLARATION = /^export type (\w+) = .*$/gm;
const ROW = /^ {2}"([^"]+)": (\[.*), \[[\d, ]*\]\],$/gm;
const COLLECTION = /^ {2}readonly (\w+): \{$/;
const COLLECTION_END = /^ {2}\};$/;
const DOC = /^ +\/\*\* .* \*\/$/;
const MEMBER = /^ {2}(?: {2})?(\w+)\(/;

/** The lines of each member of `Client`, by its path (`workItems.get`, `build`). */
const membersOf = (text: string): ReadonlyMap<string, string> => {
  const members = new Map<string, string>();
  let collection: string | undefined;
  let doc = "";
  for (const line of text.split("\n")) {
    const opened = COLLECTION.exec(line)?.[1];
    const member = MEMBER.exec(line)?.[1];
    if (opened !== undefined) collection = opened;
    else if (COLLECTION_END.test(line)) collection = undefined;
    else if (DOC.test(line)) doc = line;
    else if (member !== undefined) {
      members.set(collection === undefined ? member : `${collection}.${member}`, `${doc}\n${line}`);
      doc = "";
    }
  }
  return members;
};

/** All a printed client says of each operation, by operation id. */
const operationsOf = (text: string): ReadonlyMap<string, string> => {
  const types = new Map(
    [...text.matchAll(DECLARATION)].map((match) => [match[1] as string, match[0]]),
  );
  const members = membersOf(text);
  const operations = new Map<string, string>();
  for (const [, id = "", route = ""] of text.matchAll(ROW)) {
    const own = `${route}\n${members.get(id.split(".").map(camel).join(".")) ?? ""}`;
    const reached = new Set<string>();
    // grows as it is read: each declaration reached names more
    const unread = [own];
    for (const part of unread)
      for (const [word] of part.matchAll(/\w+/g)) {
        const declaration = types.get(word);
        if (declaration === undefined || reached.has(word)) continue;
        reached.add(word);
        unread.push(declaration);
      }
    operations.set(id, [own, ...[...reached].sort().map((name) => types.get(name))].join("\n"));
  }
  return operations;
};

/** How the committed client differs from `text`. */
const difference = (out: string, committed: string | undefined, text: string): string => {
  const before = operationsOf(committed ?? "");
  const after = operationsOf(text);
  const named = [
    ["added", [...after.keys()].filter((id) => !before.has(id))],
    ["removed", [...before.keys()].filter((id) => !after.has(id))],
    [
      "changed",
      [...after.keys()].filter((id) => before.has(id) && before.get(id) !== after.get(id)),
    ],
  ] as const;
  const listed = named
    .filter(([, ids]) => ids.length > 0)
    .map(([what, ids]) => `${what} ${ids.join(", ")}`);
  if (listed.length === 0) {
    const old = (committed ?? "").split("\n");
    const now = text.split("\n");
    let line = 0;
    while (line < old.length && old[line] === now[line]) line++;
    listed.push(`line ${line + 1} differs, outside every operation`);
  }
  return `${out} ${committed === undefined ? "is missing" : "is out of date"}: ${listed.join("; ")}`;
};

const out = pathArgument().meta({ description: "The file to write", cli: { valueName: "FILE" } });
const credentialEnv = z
  .string()
  .regex(/^[A-Za-z_][A-Za-z0-9_]*$/)
  .optional()
  .meta({
    description: "The environment variable that holds the Authorization value sent to the server",
    cli: { valueName: "NAME" },
  });

const generate = defineOperation(
  {
    operation: "generate",
    summary:
      "Write the typed TypeScript client of an atip/2 server, from its address or a saved catalog; with --check, compare the file with it instead",
    effect: "write",
    idempotency: "replay-safe",
    effectNote: "Replaces the file --out names; with --check it writes nothing",
    input: z.object({
      source: z
        .string()
        .min(1)
        .meta({
          description:
            "The server's address, such as https://host/base/v1, or a file that pull saved",
          cli: { position: 0 },
        }),
      out,
      check: z
        .boolean()
        .optional()
        .describe("Write nothing; fail when the file differs from the client or is missing"),
      credentialEnv,
    }),
    errors: [...READ_ERRORS, ClientFailed],
    outputs: [
      report(
        "ClientReport",
        z.object({ out: z.string(), operations: z.int(), written: z.boolean() }),
      ),
    ],
    examples: [
      { source: "https://api.example.com/v1", out: "src/client.ts" },
      { source: "catalog.json", out: "src/client.ts", check: true },
    ],
    text: (data) =>
      data.written
        ? `wrote ${data.out}: ${data.operations} operations\n`
        : `${data.out} is up to date: ${data.operations} operations\n`,
  },
  (args) =>
    attempt(async () => {
      const secret = credential(args.credentialEnv);
      const catalog = await load(args.source, secret);
      const text = clientSource(catalog);
      const check = args.check === true;
      let stale: string | undefined;
      if (check) {
        const committed = await committedText(args.out);
        if (committed !== text) stale = difference(args.out, committed, text);
      } else await save(args.out, text, secret);
      return {
        stale,
        data: { out: args.out, operations: catalog.operations.length, written: !check },
      };
    }).pipe(
      Effect.flatMap(({ stale, data }) =>
        stale === undefined
          ? Effect.succeed(data)
          : ClientFailed.fail({
              message: stale,
              hint: { text: "generate again without --check" },
            }),
      ),
    ),
);

const pull = defineOperation(
  {
    operation: "pull",
    summary: "Save an atip/2 server's catalog to a file that generate reads without the server",
    effect: "write",
    idempotency: "replay-safe",
    effectNote: "Replaces the file --out names",
    input: z.object({
      url: z
        .string()
        .regex(ADDRESS)
        .meta({
          description: "The server's address, such as https://host/base/v1",
          cli: { position: 0 },
        }),
      out,
      credentialEnv,
    }),
    errors: READ_ERRORS,
    outputs: [report("PullReport", z.object({ out: z.string(), operations: z.int() }))],
    examples: [{ url: "https://api.example.com/v1", out: "catalog.json" }],
    text: (data) => `saved ${data.out}: ${data.operations} operations\n`,
  },
  (args) =>
    attempt(async () => {
      const secret = credential(args.credentialEnv);
      const catalog = await load(args.url, secret);
      // object members in name order, so that one catalog has one saved form
      const text = JSON.stringify(
        catalog,
        (_key, value: unknown) =>
          isJsonObject(value)
            ? Object.fromEntries(
                Object.entries(value).sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0)),
              )
            : value,
        2,
      );
      await save(args.out, `${text}\n`, secret);
      return { out: args.out, operations: catalog.operations.length };
    }),
);

// from dist/generate/ and from src/generate/ alike
const { version } = createRequire(import.meta.url)("../../package.json") as {
  readonly version: string;
};

process.exitCode = await runCli(
  defineTool({
    name: "atip-client",
    version,
    level: "L1",
    surface: "v1",
    operations: [generate, pull],
  }),
  process.argv.slice(2),
);
