/**
 * The CLI binding (binding-cli): argv to `{operation, arguments}`, the envelope or the NDJSON stream on stdout, exit
 * 0, 1 or 2 from `ok` and `error.refused`. The argv grammar of ATIP-0033 2 (long options joined or separate, declared shorts,
 * operands by `cli.position`, comma lists, counts, `--`), with the form of all of argv judged before a value is converted
 * (ATIP-0033 2.4 and 2.5), `--input` from inline JSON, a file or stdin, merged with argv (ATIP-0034 3) or run as a batch
 * (ATIP-0047 2), `cli.env`, `--help` and `--version`, and text mode for a person.
 */
import * as NodeFileSystem from "@effect/platform-node-shared/NodeFileSystem";
import * as NodeStdio from "@effect/platform-node-shared/NodeStdio";
import { Bytes, Data, Effect, FileSystem, Option, type PlatformError, Stdio, Stream } from "effect";
import * as Ndjson from "effect/encoding/Ndjson";
import type { CatalogOperation } from "./catalog.ts";
import { type FailureDetails, UndeclaredFailure } from "./codes.ts";
import {
  type AnswerEnvelope,
  built,
  failureEnvelope,
  failureOf,
  schemaVersionOf,
  unknownArgument,
  unresolved,
} from "./core.ts";
import { splitFieldList } from "./fields.ts";
import {
  compact,
  isJson,
  isJsonObject,
  type Json,
  type JsonObject,
  sameJson,
  setMember,
} from "./json.ts";
import { jsonText } from "./json-text.ts";
import { CONTROL_ARGUMENTS, splitId, type ValueType } from "./operation.ts";
import { filePlanStore } from "./plan-files.ts";
import { renderCliStep } from "./steps.ts";
import type { Tool } from "./tool.ts";

/** What the CLI reads and writes, with the services `R` it needs for that; `processIo()` is the process's own. */
export interface CliIo<R = never> {
  readonly env: Readonly<Record<string, string | undefined>>;
  readonly stdinIsTty: boolean;
  /** The whole of stdin. */
  readonly readStdin: Effect.Effect<Uint8Array, PlatformError.PlatformError, R>;
  readonly readFile: (path: string) => Effect.Effect<Uint8Array, PlatformError.PlatformError, R>;
  readonly stdout: (chunk: string | Uint8Array) => Effect.Effect<void, never, R>;
  readonly stderr: (chunk: string) => Effect.Effect<void, never, R>;
}

/** The whole of stdin. */
const readStdin = Effect.gen(function* () {
  const stdio = yield* Stdio.Stdio;
  return Bytes.concat(yield* Stream.runCollect(stdio.stdin));
});

/**
 * The process's stdin, stdout, stderr, environment and file system. A write is a plain call, not a `Stdio` sink: a
 * `CliIo` writes before it returns, which a sink does not promise.
 */
export const processIo = (): CliIo => ({
  env: process.env,
  stdinIsTty: process.stdin.isTTY === true,
  readStdin: Effect.provide(readStdin, NodeStdio.layer),
  readFile: (path) =>
    FileSystem.FileSystem.pipe(
      Effect.flatMap((files) => files.readFile(path)),
      Effect.provide(NodeFileSystem.layer),
    ),
  stdout: (chunk) => Effect.sync(() => void process.stdout.write(chunk)),
  stderr: (chunk) => Effect.sync(() => void process.stderr.write(chunk)),
});

type Argument = CatalogOperation["arguments"][number];

/** `--name`, `--name=value` or `-` with one letter (ATIP-0033 2.1): the name, and the value joined to it. */
const OPTION = /^(?:(--[a-z][a-z0-9]*(?:-[a-z0-9]+)*)(=.*)?|-[A-Za-z])$/s;
/** The transport flags that take no value (ATIP-0033 4). */
const SWITCHES: Readonly<Record<string, true>> = {
  "--json": true,
  "--help": true,
  "-h": true,
  "--version": true,
  "-V": true,
};
const INTEGER = /^-?(0|[1-9][0-9]*)$/;
const NUMBER = /^-?(0|[1-9][0-9]*)(\.[0-9]+)?([eE][+-]?[0-9]+)?$/;

const kebab = (name: string) => name.replace(/[A-Z]/g, (c) => `-${c.toLowerCase()}`);
const camel = (name: string) => name.replace(/-([a-z0-9])/g, (_, c: string) => c.toUpperCase());

/** A CLI refusal before the operation runs: its envelope, exit 2. */
class Refusal extends Data.TaggedError("Refusal")<{
  readonly code: string;
  readonly details: FailureDetails;
}> {}
const refusal = (code: string, details: FailureDetails): Refusal => new Refusal({ code, details });
const syntax = (message: string): Refusal =>
  refusal("INPUT_INVALID", { message, reason: "SYNTAX", field: "" });

/** What `read` makes of argv or a document, or the refusal it threw. */
const reading = <A>(read: () => A): Effect.Effect<A, Refusal> =>
  Effect.try({
    try: read,
    catch: (thrown) => {
      if (thrown instanceof Refusal) return thrown;
      // anything but a refusal is a defect, and stays one
      throw thrown;
    },
  });

/** A word of a `json` argument: any JSON value but `null`. */
const jsonWord = (argument: Argument, word: string, field: string): Json => {
  const read = jsonText(word);
  if (Option.isNone(read))
    throw refusal("INPUT_INVALID", {
      message: `${argument.name} must be JSON`,
      reason: "INVALID_VALUE",
      field,
    });
  if (read.value === null)
    throw refusal("INPUT_INVALID", {
      message: `${argument.name} must not be null`,
      reason: "INVALID_VALUE",
      field,
    });
  return read.value;
};

const asWord = (_argument: Argument, word: string): Json => word;

/** One argv word as a value of each type (ATIP-0033 2.3); an integer that does not parse stays a string for the core to refuse. */
const CONVERSIONS = {
  boolean: asWord,
  enum: asWord,
  path: asWord,
  string: asWord,
  integer: (_argument, word) => (INTEGER.test(word) ? Number(word) : word),
  number: (_argument, word) =>
    NUMBER.test(word) && Number.isFinite(Number(word)) ? Number(word) : word,
  json: jsonWord,
} satisfies Record<ValueType, (argument: Argument, word: string, field: string) => Json>;

/** One argv word as the argument's value. */
const convert = (argument: Argument, word: string, field: string): Json =>
  CONVERSIONS[argument.valueType ?? "string"](argument, word, field);

/** The items a document holds under a name whose values are appended. */
const itemsIn = (value: Json | undefined): ReadonlyArray<Json> =>
  Array.isArray(value) ? value : [];

/** Puts one argv or `env` value of `argument` into `document`: comma lists split, repeats appended (ATIP-0033 3.2). */
const put = (document: Record<string, Json>, argument: Argument, word: string): void => {
  const name = argument.name;
  if (name === "fields") {
    const paths = splitFieldList(word);
    if (paths === undefined)
      throw refusal("INPUT_INVALID", {
        message: `--fields: a bracketed key is not closed`,
        reason: "INVALID_VALUE",
        field: "/fields",
      });
    document[name] = [...itemsIn(document[name]), ...paths];
    return;
  }
  // `sort` lists field paths, so it splits as `--fields` does: at commas outside bracketed keys (ATIP-0031 5, ATIP-0029 1)
  const pieces =
    argument.cli?.commaList !== true
      ? [word]
      : name === "sort"
        ? splitFieldList(word)
        : word.split(",");
  if (pieces === undefined)
    throw refusal("INPUT_INVALID", {
      message: `--${name}: a bracketed key is not closed`,
      reason: "INVALID_VALUE",
      field: `/${name}`,
    });
  const before = itemsIn(document[name]).length;
  const empty = pieces.findIndex((piece) => piece === "");
  if (argument.cli?.commaList === true && empty >= 0)
    throw refusal("INPUT_INVALID", {
      message: `${name} has an empty item`,
      reason: "INVALID_VALUE",
      field: `/${name}/${before + empty}`,
    });
  const values = pieces.map((piece, index) =>
    convert(argument, piece, argument.repeatable ? `/${name}/${before + index}` : `/${name}`),
  );
  // a split gives one piece at least
  const [value = word] = values;
  document[name] = argument.repeatable ? [...itemsIn(document[name]), ...values] : value;
};

/** What argv holds after the command words, its form judged: the switches already set, and each value still a word. */
interface Parsed {
  readonly document: Record<string, Json>;
  readonly values: ReadonlyArray<readonly [Argument, string]>;
  readonly input?: string;
}

/**
 * The options and operands after the command words (ATIP-0033 2). The elements are read in order and the first one at
 * fault is refused, then the operands are counted (ATIP-0033 2.4 and 2.5); no value is converted here.
 */
const readArgv = (
  id: string,
  args: ReadonlyArray<Argument>,
  argv: ReadonlyArray<string>,
): Parsed => {
  const document: Record<string, Json> = {};
  const values: Array<readonly [Argument, string]> = [];
  const operands: Array<string> = [];
  let input: string | undefined;
  for (let index = 0; index < argv.length; index++) {
    const word = argv[index] ?? "";
    if (word === "--") {
      operands.push(...argv.slice(index + 1));
      break;
    }
    if (word === "-" || !word.startsWith("-")) {
      operands.push(word);
      continue;
    }
    const option = OPTION.exec(word);
    if (option === null) throw syntax("a word that starts with - is no option name");
    const flag = option[1] ?? word;
    const joined = option[2]?.slice(1);
    const valueOf = (): string => {
      if (joined !== undefined) return joined;
      const next = argv[index + 1];
      if (next === undefined || (next.startsWith("-") && next !== "-"))
        throw syntax(`${flag} takes a value`);
      index += 1;
      return next;
    };
    if (Object.hasOwn(SWITCHES, flag)) {
      if (joined !== undefined) throw syntax(`${flag} takes no value`);
      continue;
    }
    if (flag === "--input") {
      if (input !== undefined) throw syntax("--input is given twice");
      input = valueOf();
      continue;
    }
    const long = flag.startsWith("--");
    // an operand's name is no option
    const argument = args.find(
      (candidate) =>
        candidate.cli?.position === undefined &&
        (long ? `--${kebab(candidate.name)}` === flag : `-${candidate.cli?.short}` === flag),
    );
    if (argument === undefined)
      throw refusal(
        "INPUT_INVALID",
        unknownArgument(
          id,
          args.map((candidate) => candidate.name),
          long ? camel(flag.slice(2)) : flag.slice(1),
        ),
      );
    const count = argument.cli?.count === true;
    if (count || argument.valueType === "boolean") {
      if (joined !== undefined) throw syntax(`${flag} takes no value`);
      const held = document[argument.name];
      document[argument.name] = count ? (typeof held === "number" ? held : 0) + 1 : true;
      continue;
    }
    if (argument.repeatable !== true && values.some(([earlier]) => earlier === argument))
      throw syntax(`${flag} is given twice`);
    values.push([argument, valueOf()]);
  }
  const positional = args
    .filter((argument) => argument.cli?.position !== undefined)
    .toSorted((a, b) => (a.cli?.position ?? 0) - (b.cli?.position ?? 0));
  if (operands.length > positional.length && positional.at(-1)?.cli?.variadic !== true)
    throw syntax("an operand the operation does not take");
  // past the last position, every operand is one more value of the variadic argument there
  for (const [at, word] of operands.entries()) {
    // an operand of an operation that takes none was refused above
    const argument = positional[Math.min(at, positional.length - 1)];
    if (argument !== undefined) values.push([argument, word]);
  }
  return { document, values, ...(input === undefined ? {} : { input }) };
};

/** What a `--input` source holds: one document, or a batch (an array or NDJSON). */
type InputSource = { readonly document: JsonObject } | { readonly batch: ReadonlyArray<Json> };

/** The values of a text of which every line is one JSON value; blank lines, of spaces and tabs, are none. */
const ndjsonValues = (text: string): Effect.Effect<ReadonlyArray<Json>, Refusal> =>
  Stream.make(text).pipe(
    Stream.pipeThroughChannel(Ndjson.decodeString({ ignoreEmptyLines: true })),
    Stream.runCollect,
    Effect.mapError(() =>
      refusal("INPUT_INVALID", {
        message: "the --input value is not JSON",
        reason: "NOT_JSON",
        field: "",
      }),
    ),
    Effect.flatMap((values) =>
      values.every(isJson)
        ? Effect.succeed<ReadonlyArray<Json>>(values)
        : Effect.fail(
            refusal("INPUT_INVALID", {
              message: "the --input value is not JSON",
              reason: "NOT_JSON",
              field: "",
            }),
          ),
    ),
  );

/** The values of a `--input` source (ATIP-0034 1 and 2, ATIP-0047 1.1). */
const parseInput = Effect.fnUntraced(function* (
  text: string,
): Effect.fn.Return<InputSource, Refusal> {
  if (text.trim() === "")
    return yield* refusal("INPUT_INVALID", {
      message: "the --input source is empty",
      reason: "EMPTY",
      field: "",
    });
  const read = jsonText(text);
  // the whole is not one JSON value and every line is: an NDJSON batch; an element that is no object is refused by the caller (ATIP-0047 1.2)
  if (Option.isNone(read)) return { batch: yield* ndjsonValues(text) };
  const whole = read.value;
  if (Array.isArray(whole)) return { batch: whole };
  if (!isJsonObject(whole))
    return yield* refusal("INPUT_INVALID", {
      message: "the --input value is not an object",
      reason: "NOT_OBJECT",
      field: "",
    });
  return { document: whole };
});

/** A document's control arguments are refused: they are flags only (ATIP-0034 3.1). */
const controlInDocument = (document: Json, prefix: string): void => {
  if (!isJsonObject(document)) return;
  const key = Object.keys(document).find((name) =>
    CONTROL_ARGUMENTS.some((control) => control === name),
  );
  if (key !== undefined)
    throw refusal("INPUT_INVALID", {
      message: `${key} is a control argument: give it as --${kebab(key)}`,
      reason: "CONTROL_IN_DOCUMENT",
      field: `${prefix}/${key}`,
    });
};

/** A word of a command line as a shell reads it back. */
const shellWord = (word: string): string =>
  /^[A-Za-z0-9_.,:=/@-]+$/.test(word) ? word : `'${word.replaceAll("'", `'\\''`)}'`;

/** The help text of the root, a collection or an operation (ATIP-0035 1); its first line points agents to `schema`. */
const helpText = (
  tool: Tool<unknown>,
  id: string,
  operation: CatalogOperation | undefined,
): string => {
  const catalog = tool.catalog("cli");
  const pointer = `Agents: \`${tool.name} schema --json\` lists what ${tool.name} does and \`${tool.name} schema <ID> --json\` describes one operation or collection${
    catalog.level === "L2"
      ? `; \`${tool.name} skills list\` and \`${tool.name} skills get <ID>\` for the guides`
      : ""
  }.`;
  const lines = [pointer, ""];
  if (operation !== undefined) {
    const args = operation.arguments;
    const operands = args
      .filter((argument) => argument.cli?.position !== undefined)
      .toSorted((a, b) => (a.cli?.position ?? 0) - (b.cli?.position ?? 0))
      .map((argument) => {
        const operand = `<${argument.cli?.valueName ?? argument.name.toUpperCase()}>`;
        return argument.required === true ? operand : `[${operand}]`;
      });
    lines.push(
      `Usage: ${tool.name} ${id.split(".").join(" ")} ${[...operands, "[OPTIONS]"].join(" ")}`,
      "",
      operation.document.summary,
      "",
    );
    for (const argument of args) {
      const flag =
        argument.cli?.position !== undefined
          ? `<${argument.cli.valueName ?? argument.name.toUpperCase()}>`
          : `${argument.cli?.short === undefined ? "" : `-${argument.cli.short}, `}--${kebab(argument.name)}${
              argument.valueType === "boolean" || argument.cli?.count === true
                ? ""
                : ` ${argument.cli?.valueName ?? kebab(argument.name).replaceAll("-", "_").toUpperCase()}`
            }`;
      const required = argument.required === true ? " (required)" : "";
      lines.push(`  ${flag}${required}`, `      ${"help" in argument ? argument.help : ""}`);
    }
    if (operation.document.planMemory !== undefined && tool.sessionEnv !== undefined)
      lines.push(
        "",
        `  --commit without --plan-digest carries out the plan last previewed under the same $${tool.sessionEnv}.`,
        "",
      );
    lines.push(
      "  --input <JSON|FILE|->",
      "      The input document as JSON",
      "  --json",
      "      Print the envelope",
    );
    const [example] = operation.document.examples;
    if (example !== undefined) {
      const argv = renderCliStep(catalog, { operation: id, arguments: example });
      lines.push("", `Example: ${[tool.name, ...argv].map(shellWord).join(" ")}`);
    }
  } else if (id === "") {
    lines.push(
      `Usage: ${tool.name} <COMMAND> [OPTIONS]`,
      `       ${tool.name} <COLLECTION> <COMMAND> [OPTIONS]`,
      "",
    );
    for (const entry of catalog.tree.operations)
      if (!entry.operation.includes(".")) lines.push(`  ${entry.operation}  ${entry.summary}`);
    // the collections of no group, then each group with its own (ATIP-0035 1.4)
    const groups = catalog.tree.groups ?? [];
    const summaries = catalog.tree.collections ?? [];
    const grouped = new Set(groups.flatMap((group) => group.collections));
    for (const entry of summaries)
      if (!grouped.has(entry.collection)) lines.push(`  ${entry.collection}  ${entry.summary}`);
    for (const { group, summary, collections } of groups) {
      lines.push("", `${summary} (${group}):`);
      for (const name of collections)
        lines.push(`  ${name}  ${catalog.collections.get(name)?.summary ?? ""}`);
    }
  } else {
    const collection = catalog.collections.get(id);
    lines.push(`Usage: ${tool.name} ${id} <COMMAND> [OPTIONS]`, "", collection?.summary ?? "", "");
    for (const entry of collection?.operations ?? [])
      lines.push(`  ${splitId(entry.operation).verb}  ${entry.summary}`);
  }
  return `${lines.join("\n")}\n`;
};

const exitOf = (envelope: AnswerEnvelope): number =>
  envelope.ok ? 0 : envelope.error.refused ? 2 : 1;

/** Writes an envelope: one compact line in JSON mode; in text mode `data` for a person and the error on stderr. */
const writeEnvelope = Effect.fnUntraced(function* <R>(
  tool: Tool<unknown>,
  io: CliIo<R>,
  json: boolean,
  envelope: AnswerEnvelope,
  operation?: CatalogOperation,
): Effect.fn.Return<number, never, R> {
  const exit = exitOf(envelope);
  if (json) {
    yield* io.stdout(`${compact(envelope)}\n`);
    return exit;
  }
  const { data } = envelope;
  if (data !== undefined && exit !== 2) {
    const id = operation?.document.operation;
    const text = operation?.definition?.spec.text;
    if (id === "skills.get" && isJsonObject(data)) yield* io.stdout(String(data["text"]));
    else if (text !== undefined) yield* io.stdout(text(data));
    else yield* io.stdout(`${JSON.stringify(data, null, 2)}\n`);
  }
  if (!envelope.ok) {
    yield* io.stderr(`${tool.name}: ${envelope.error.message}\n`);
    const hint = envelope.error["hint"];
    if (isJsonObject(hint) && typeof hint["text"] === "string")
      yield* io.stderr(`hint: ${hint["text"]}\n`);
  }
  return exit;
});

/**
 * Runs one command line (`argv` without the tool name) and answers its exit status (ATIP-0011 1.1). JSON mode is
 * `--json` anywhere before `--` (ATIP-0010 1.4). It fails when stdin cannot be read.
 */
export const runCli = Effect.fnUntraced(function* <R = never, RIo = never>(
  tool: Tool<R>,
  argv: ReadonlyArray<string>,
  io: CliIo<RIo> = processIo(),
): Effect.fn.Return<number, PlatformError.PlatformError, R | RIo> {
  const dashes = argv.indexOf("--");
  const json = (dashes < 0 ? argv : argv.slice(0, dashes)).includes("--json");
  const core = tool.core;
  const catalog = tool.catalog("cli");
  for (const [id, { document }] of catalog.operations) {
    const memory = document.planMemory;
    if (memory !== undefined && memory.directory === undefined)
      throw new Error(`${id}: planMemory names no directory, which a CLI needs (ATIP-0041 1.6)`);
  }
  // an undeclared failure is written through `io`; a thrown defect stays silent on the CLI
  const defect = (error: unknown) =>
    error instanceof UndeclaredFailure ? io.stderr(`${error.message}\n`) : Effect.void;
  const refuse = (operation: CatalogOperation | undefined, { code, details }: Refusal) =>
    writeEnvelope(
      tool,
      io,
      json,
      failureEnvelope(
        core,
        operation?.document.operation,
        operation === undefined ? "1.0" : schemaVersionOf(operation),
        failureOf(code, details),
      ),
    );
  // the command words (2.1.1): a root operation, or a collection and its verb
  let start = 0;
  while (argv[start] === "--json") start++;
  const word = (at: number): string | undefined => {
    const candidate = argv[at];
    return candidate === undefined || candidate.startsWith("-") ? undefined : candidate;
  };
  const first = word(start);
  const second =
    first !== undefined && catalog.collections.has(first) ? word(start + 1) : undefined;
  const id = first === undefined ? "" : second === undefined ? first : `${first}.${second}`;
  const index = start + (first === undefined ? 0 : 1) + (second === undefined ? 0 : 1);
  if (id !== "" && !catalog.operations.has(id) && !catalog.collections.has(id))
    return yield* writeEnvelope(tool, io, json, unresolved(core, catalog, id));
  const operation = catalog.operations.get(id);
  // options stand before `--`
  const options = argv.slice(index, dashes < 0 ? argv.length : dashes);
  const wantsHelp = options.includes("--help") || options.includes("-h");
  const wantsVersion = options.includes("--version") || options.includes("-V");
  // with `--json`, `--help` and `--version` are answered before the rest of argv is read (ATIP-0033 2.5)
  if (json && (wantsHelp || wantsVersion))
    return yield* refuse(
      operation,
      refusal("INPUT_INVALID", {
        message: wantsHelp
          ? "--help prints text for a person"
          : "--version prints text for a person",
        field: "",
        hint: wantsHelp
          ? {
              text: "use schema for machine-readable self-description",
              operation: "schema",
              ...(id === ""
                ? {}
                : { arguments: { [operation === undefined ? "collection" : "operation"]: id } }),
            }
          : { text: `run ${tool.name} --version, or read meta.toolVersion` },
      }),
    );
  if (operation === undefined) {
    if (wantsHelp || wantsVersion) {
      yield* io.stdout(
        wantsVersion ? `${tool.name} ${tool.version}\n` : helpText(tool, id, undefined),
      );
      return 0;
    }
    return yield* writeEnvelope(tool, io, json, unresolved(core, catalog, id));
  }
  return yield* Effect.gen(function* () {
    const args = operation.arguments;
    const parsed = yield* reading(() => readArgv(id, args, argv.slice(index)));
    // text mode: a malformed argv is refused even beside `--help`
    if (wantsHelp || wantsVersion) {
      yield* io.stdout(
        wantsVersion ? `${tool.name} ${tool.version}\n` : helpText(tool, id, operation),
      );
      return 0;
    }
    let input: InputSource | undefined;
    let bytes: number | undefined;
    if (parsed.input !== undefined) {
      const source = parsed.input;
      let raw: Uint8Array;
      if (source.startsWith("{") || source.startsWith("[")) raw = new TextEncoder().encode(source);
      else if (source === "")
        return yield* refusal("INPUT_INVALID", {
          message: "the --input value is empty",
          reason: "EMPTY",
          field: "",
        });
      else if (source === "-") {
        if (io.stdinIsTty)
          return yield* refusal("INPUT_INVALID", {
            message: "--input - reads stdin, which is a terminal",
            reason: "STDIN_TTY",
            field: "",
          });
        raw = yield* io.readStdin;
      } else {
        raw = yield* Effect.mapError(io.readFile(source), () =>
          // failure-policy: why the source cannot be read may name a path of the host, so the refusal says only that
          refusal("INPUT_INVALID", {
            message: "cannot read the --input source",
            reason: "UNREADABLE",
            field: "",
          }),
        );
      }
      const max = operation.document.input.maxBytes;
      if (raw.length > max)
        return yield* refusal("INPUT_TOO_LARGE", {
          message: `the --input source is ${raw.length} bytes, over input.maxBytes ${max}`,
          reason: "TOO_MANY_BYTES",
          field: "",
        });
      bytes = raw.length;
      input = yield* parseInput(new TextDecoder().decode(raw));
      if ("batch" in input) {
        if (operation.document.input.batch !== true)
          return yield* refusal("INPUT_INVALID", {
            message: `${id} takes one input document, not a batch`,
            reason: "BATCH_UNSUPPORTED",
            field: "",
          });
        for (const [at, item] of input.batch.entries()) {
          if (!isJsonObject(item))
            return yield* refusal("INPUT_INVALID", {
              message: `item ${at} is not an object`,
              reason: "NOT_OBJECT",
              field: `/${at}`,
            });
          yield* reading(() => controlInDocument(item, `/${at}`));
        }
      } else {
        const { document } = input;
        yield* reading(() => controlInDocument(document, ""));
      }
    }
    // argv's values, after the source of `--input` (ATIP-0033 2.5)
    const explicit = parsed.document;
    yield* reading(() => {
      for (const [argument, word] of parsed.values) put(explicit, argument, word);
    });
    if (input !== undefined && "batch" in input) {
      if (Object.keys(explicit).length > 0)
        return yield* syntax("a batch takes its arguments from --input only");
      const report = yield* tool.handleBatch(id, input.batch, { defect });
      return yield* writeEnvelope(tool, io, json, built(report), operation);
    }
    const document: Record<string, Json> = { ...explicit };
    for (const [name, value] of Object.entries(input?.document ?? {})) {
      if (Object.hasOwn(explicit, name) && !sameJson(explicit[name], value))
        return yield* refusal("INPUT_CONFLICT", {
          message: "an argument is given twice with different values",
          field: `/${name}`,
        });
      setMember(document, name, value);
    }
    // absent arguments from their environment variables (2.3.3)
    const filled: Array<string> = [];
    for (const argument of args) {
      const variable = argument.cli?.env;
      if (variable === undefined || Object.hasOwn(document, argument.name)) continue;
      const value = io.env[variable];
      if (value === undefined) continue;
      if (argument.valueType === "boolean")
        document[argument.name] = value !== "" && value !== "0" && value !== "false";
      else yield* reading(() => put(document, argument, value));
      filled.push(argument.name);
    }
    // the party that reads this process's answers, and where the plans it was shown are noted (ATIP-0041 1.6)
    const session = tool.sessionEnv === undefined ? undefined : io.env[tool.sessionEnv];
    const directory = operation.document.planMemory?.directory;
    const answer = yield* tool.handle(
      "cli",
      { operation: id, arguments: document },
      {
        filled,
        defect,
        ...(bytes === undefined ? {} : { bytes }),
        ...(session === undefined ? {} : { session }),
        ...(directory === undefined ? {} : { plans: filePlanStore(directory) }),
      },
    );
    if (answer.kind === "envelope")
      return yield* writeEnvelope(tool, io, json, built(answer.envelope), operation);
    let last: JsonObject | undefined;
    // NDJSON, each line written as it arrives: the stream's lines in JSON mode, the data of its events in text mode
    yield* answer.lines.pipe(
      Stream.tap((line) =>
        Effect.sync(() => {
          last = line;
        }),
      ),
      Stream.filter((line) => json || line["type"] === "event"),
      Stream.map((line) => (json ? line : line["data"])),
      Stream.pipeThroughChannel(Ndjson.encodeString()),
      // a line of JSON is always written as one
      Stream.orDie,
      Stream.runForEach((text) => io.stdout(text)),
    );
    const result = last?.["result"];
    // the last line of a stream is its `end`, which holds the envelope
    if (!isJsonObject(result)) return 1;
    return json
      ? exitOf(built(result))
      : yield* writeEnvelope(tool, io, false, built(result), operation);
  }).pipe(Effect.catchTag("Refusal", (refused) => refuse(operation, refused)));
});
