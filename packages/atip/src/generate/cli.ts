#!/usr/bin/env node
/**
 * `atip-client`: the typed client of an atip/2 server, as an atip/2 tool of this package. `generate` writes the client,
 * and with `--decoders` the schemas that check its answers, from a server or a saved catalog, or with `--check` compares
 * committed ones with them; `pull` saves the catalog.
 *
 * Exit status follows from each code's condition (ATIP-0011 1.1, ATIP-0002 2.2): `CLIENT_FAILED` ran and exits 1; the
 * other codes refuse and exit 2. A refusal leaves the output files as they were.
 *
 * What `--check` names: an operation is its row of the route table, its member of `Client` with the doc comment, and
 * every type these name, directly or through another; of the decoders, its entries and every schema they name. It is
 * added or removed with its row, and changed when any of that differs, so a change of a shared type names every
 * operation that reaches it. A difference outside all operations (a hand edit) is named by its first line.
 */
import { createRequire } from "node:module";
import * as NodeFileSystem from "@effect/platform-node-shared/NodeFileSystem";
import * as NodePath from "@effect/platform-node-shared/NodePath";
import {
  Config,
  Effect,
  FileSystem,
  Layer,
  Order,
  Path,
  type PlatformError,
  Redacted,
} from "effect";
import { z } from "zod";
import { runCli } from "../cli.ts";
import { camel } from "../client/camel.ts";
import { CoreErrors, type CoreFailure, defineError, type FailureOf } from "../codes.ts";
import { isJsonObject, isRecord, isString } from "../json.ts";
import { jsonText } from "../json-text.ts";
import { defineOperation, report } from "../operation.ts";
import { orDefect } from "../thrown.ts";
import { defineTool } from "../tool.ts";
import { pathArgument } from "../zod.ts";
import { CatalogError, clientSource, decoderSource, parseCatalog, readCatalog } from "./index.ts";

const ClientFailed = defineError({
  code: "CLIENT_FAILED",
  meaning: "A generated file is not what the catalog gives",
  fix: "Generate the files again without --check",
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

/** A `CatalogError` as the operation's failure; anything else is a defect. */
const refusal = (error: unknown): Effect.Effect<never, ReadFailure> =>
  error instanceof CatalogError
    ? REFUSALS[error.code].fail({ message: error.message })
    : Effect.die(error);

/** A check or a print of a catalog, which throws a `CatalogError` to refuse. */
const refusing = <A>(work: () => A): Effect.Effect<A, ReadFailure> =>
  Effect.sync(work).pipe(
    // failure-policy: a `CatalogError` becomes the operation's failure and anything else dies
    Effect.catchDefect(refusal),
  );

/** The `Authorization` value in the variable `name`; no message, output or file holds it. */
const credential = Effect.fn("atip-client.credential")(function* (name: string | undefined) {
  if (name === undefined) return undefined;
  const missing = () =>
    CredentialRequired.make({
      message: `the environment variable ${name}, which --credential-env names, is not set`,
      field: "/credentialEnv",
    });
  const found = yield* Config.Redacted(name).pipe(Effect.mapError(missing));
  // as `Headers` sends it
  const value = Redacted.value(found).trim();
  if (value === "") return yield* Effect.fail(missing());
  return Redacted.make(value);
});

/** A source that is an address; any other is a saved file. `[/]`, since `source` writes a bare one `\/`, no escape of I-Regexp. */
const ADDRESS = /^https?:[/]{2}[!-~]+$/;

/** A file's text, a byte order mark included: a committed file that has one differs from what is printed. */
const utf8 = new TextDecoder("utf-8", { ignoreBOM: true });

const textOf = Effect.fn("atip-client.read")(function* (path: string) {
  const files = yield* FileSystem.FileSystem;
  return utf8.decode(yield* files.readFile(path));
});

/** The code Node gave a file operation that failed, such as `EACCES`. */
const errnoOf = (error: PlatformError.PlatformError): string => {
  const { cause } = error.reason;
  return isRecord(cause) && isString(cause["code"]) ? cause["code"] : "unknown error";
};

const load = Effect.fn("atip-client.load")(function* (
  source: string,
  secret: Redacted.Redacted | undefined,
) {
  if (ADDRESS.test(source))
    return yield* orDefect(() =>
      readCatalog({
        url: source,
        ...(secret === undefined ? {} : { headers: { authorization: Redacted.value(secret) } }),
      }),
    ).pipe(
      // failure-policy: a `CatalogError` becomes the operation's failure and anything else dies
      Effect.catchDefect(refusal),
    );
  const value = yield* textOf(source).pipe(
    Effect.flatMap((text) => Effect.fromOption(jsonText(text))),
    Effect.mapError(() =>
      CatalogInvalid.make({
        message: `${source} is no saved catalog: it cannot be read as JSON`,
      }),
    ),
  );
  return yield* refusing(() => parseCatalog(value));
});

/** A file the command writes or compares: where it is, the argument that names it and what it should hold. */
interface Output {
  readonly out: string;
  readonly field: "/out" | "/decoders";
  readonly text: string;
}

const unwritable = ({ out, field }: Output, code: string) =>
  CoreErrors.INPUT_INVALID.make({ message: `cannot write ${out} (${code})`, field });

/**
 * Writes each text to a file beside its place, then renames them over: an old file or a new one, never a part, and no
 * file is replaced before every text is written. A place that is a directory takes no file, and is refused first.
 */
const save = Effect.fn("atip-client.save")(function* (
  outputs: ReadonlyArray<Output>,
  secret: Redacted.Redacted | undefined,
) {
  // a server may echo what it was sent
  if (secret !== undefined)
    for (const { out, text } of outputs)
      if (text.includes(Redacted.value(secret)))
        return yield* CatalogInvalid.fail({
          message: `the catalog holds the value of the credential; ${out} is not written`,
        });
  const files = yield* FileSystem.FileSystem;
  for (const output of outputs) {
    // failure-policy: a place that cannot be read is no directory; writing it says what is wrong with it
    const info = yield* files.stat(output.out).pipe(Effect.option);
    if (info._tag === "Some" && info.value.type === "Directory")
      return yield* Effect.fail(unwritable(output, "EISDIR"));
  }
  const staged = outputs.map((output) => ({
    output,
    temporary: `${output.out}.${process.pid}.tmp`,
  }));
  type Staged = (typeof staged)[number];
  const step = (act: (file: Staged) => Effect.Effect<void, PlatformError.PlatformError>) =>
    Effect.forEach(
      staged,
      (file) => act(file).pipe(Effect.mapError((error) => unwritable(file.output, errnoOf(error)))),
      { discard: true },
    );
  yield* step((file) => files.writeFileString(file.temporary, file.output.text)).pipe(
    Effect.andThen(step((file) => files.rename(file.temporary, file.output.out))),
    // the write is what failed, and is what is reported
    Effect.tapError(() =>
      Effect.forEach(
        staged,
        (file) =>
          // failure-policy: a temporary file left behind changes no answer: the failure reported is the write's
          Effect.catch(files.remove(file.temporary, { force: true }), () => Effect.void),
        { concurrency: "unbounded", discard: true },
      ),
    ),
  );
});

/** The text of the file at `out`; `undefined` when there is no such file. */
const committedText = ({ out, field }: Output) =>
  textOf(out).pipe(
    // failure-policy: no file is the committed text `undefined`; any other failure is refused by its code
    Effect.catch((error) =>
      error.reason._tag === "NotFound"
        ? Effect.succeed(undefined)
        : CoreErrors.INPUT_INVALID.fail({
            message: `cannot read ${out} (${errnoOf(error)})`,
            field,
          }),
    ),
  );

/** The file system and paths of the Node or Bun process. */
const platform = Layer.merge(NodeFileSystem.layer, NodePath.layer);

// the forms `clientSource` prints, one line each
const DECLARATION = /^export type (\w+) = .*$/gm;
const ROW = /^ {2}"([^"]+)": (\[.*), \[[\d, ]*\]\],$/gm;
const COLLECTION = /^ {2}readonly (\w+): \{$/;
const COLLECTION_END = /^ {2}\};$/;
const DOC = /^ +\/\*\* .* \*\/$/;
const MEMBER = /^ {2}(?: {2})?(\w+)\(/;
// and `decoderSource`, likewise
const SCHEMA = /^const (\w+Schema): .*$/gm;
const ENTRY = /^ {2}\["([^"]+)", (SchemaParser\..*)\],$/gm;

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

/** Each operation's own text with every declaration of `text` it names, directly or through another. */
const reaching = (
  text: string,
  declaration: RegExp,
  operations: ReadonlyMap<string, string>,
): ReadonlyMap<string, string> => {
  const declarations = new Map(
    [...text.matchAll(declaration)].map((match) => [match[1] ?? "", match[0]]),
  );
  return new Map(
    [...operations].map(([id, own]) => {
      const reached = new Set<string>();
      // grows as it is read: each declaration reached names more
      const unread = [own];
      for (const part of unread)
        for (const [word] of part.matchAll(/\w+/g)) {
          const named = declarations.get(word);
          if (named === undefined || reached.has(word)) continue;
          reached.add(word);
          unread.push(named);
        }
      return [id, [own, ...[...reached].sort().map((name) => declarations.get(name))].join("\n")];
    }),
  );
};

/** All a printed client says of each operation, by operation id. */
const clientOperations = (text: string): ReadonlyMap<string, string> => {
  const members = membersOf(text);
  const operations = new Map<string, string>();
  for (const [, id = "", route = ""] of text.matchAll(ROW))
    operations.set(id, `${route}\n${members.get(id.split(".").map(camel).join(".")) ?? ""}`);
  return reaching(text, DECLARATION, operations);
};

/** All printed decoders say of each operation: its data and, of a stream, its events. */
const decoderOperations = (text: string): ReadonlyMap<string, string> => {
  const operations = new Map<string, string>();
  for (const [, id = "", entry = ""] of text.matchAll(ENTRY))
    operations.set(id, `${operations.get(id) ?? ""}\n${entry}`);
  return reaching(text, SCHEMA, operations);
};

/** How the committed file differs from `text`. */
const difference = (
  out: string,
  committed: string | undefined,
  text: string,
  operationsOf: (text: string) => ReadonlyMap<string, string>,
): string => {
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
      "Write the typed TypeScript client of an atip/2 server, from its address or a saved catalog; with --check, compare the files with it instead",
    effect: "write",
    idempotency: "replay-safe",
    effectNote: "Replaces the files --out and --decoders name; with --check it writes nothing",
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
      decoders: pathArgument()
        .optional()
        .meta({
          description:
            "The file to write the Effect schemas to that check each answer of the client",
          cli: { valueName: "FILE" },
        }),
      check: z
        .boolean()
        .optional()
        .describe(
          "Write nothing; fail when a file differs from what the catalog gives or is missing",
        ),
      credentialEnv,
    }),
    errors: [...READ_ERRORS, ClientFailed],
    outputs: [
      report(
        "ClientReport",
        z.object({
          out: z.string(),
          decoders: z.string().optional(),
          operations: z.int(),
          written: z.boolean(),
        }),
      ),
    ],
    examples: [
      { source: "https://api.example.com/v1", out: "src/client.ts" },
      { source: "catalog.json", out: "src/client.ts", decoders: "src/decoders.ts", check: true },
    ],
    text: (data) => {
      const files = data.decoders === undefined ? data.out : `${data.out} and ${data.decoders}`;
      if (data.written) return `wrote ${files}: ${data.operations} operations\n`;
      return `${files} ${data.decoders === undefined ? "is" : "are"} up to date: ${data.operations} operations\n`;
    },
  },
  Effect.fn("atip-client.generate")(function* ({ input }) {
    const paths = yield* Path.Path;
    const { decoders } = input;
    if (decoders !== undefined && paths.resolve(decoders) === paths.resolve(input.out))
      return yield* CoreErrors.INPUT_INVALID.fail({
        message: "--decoders names the file --out names",
        field: "/decoders",
      });
    const secret = yield* credential(input.credentialEnv);
    const catalog = yield* load(input.source, secret);
    // every text is printed before a file is touched: a refusal of either leaves both
    const client = yield* refusing(
      () => ({ out: input.out, field: "/out", text: clientSource(catalog) }) as const,
    );
    const checking =
      decoders === undefined
        ? undefined
        : yield* refusing(
            () => ({ out: decoders, field: "/decoders", text: decoderSource(catalog) }) as const,
          );
    const check = input.check === true;
    if (check) {
      const differing: Array<string> = [];
      for (const [file, operationsOf] of [
        [client, clientOperations],
        [checking, decoderOperations],
      ] as const) {
        if (file === undefined) continue;
        const committed = yield* committedText(file);
        if (committed !== file.text)
          differing.push(difference(file.out, committed, file.text, operationsOf));
      }
      if (differing.length > 0)
        return yield* ClientFailed.fail({
          message: differing.join("; "),
          hint: { text: "generate again without --check" },
        });
    } else yield* save(checking === undefined ? [client] : [client, checking], secret);
    return {
      out: input.out,
      ...(decoders === undefined ? {} : { decoders }),
      operations: catalog.operations.length,
      written: !check,
    };
  }, Effect.provide(platform)),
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
  Effect.fn("atip-client.pull")(function* ({ input }) {
    const secret = yield* credential(input.credentialEnv);
    const catalog = yield* load(input.url, secret);
    // object members in name order, so that one catalog has one saved form
    const text = JSON.stringify(
      catalog,
      (_key, value: unknown) =>
        isJsonObject(value)
          ? Object.fromEntries(
              Object.entries(value).sort(
                Order.mapInput(Order.String, ([name]: [string, unknown]) => name),
              ),
            )
          : value,
      2,
    );
    yield* save([{ out: input.out, field: "/out", text: `${text}\n` }], secret);
    return { out: input.out, operations: catalog.operations.length };
  }, Effect.provide(platform)),
);

// from dist/generate/ and from src/generate/ alike
const manifest: unknown = createRequire(import.meta.url)("../../package.json");
if (!isRecord(manifest) || !isString(manifest["version"]))
  throw new Error("package.json states no version");
const version = manifest["version"];

process.exitCode = await Effect.runPromise(
  runCli(
    defineTool({
      name: "atip-client",
      version,
      level: "L1",
      surface: "v1",
      operations: [generate, pull],
    }),
    process.argv.slice(2),
  ),
);
