/**
 * The CLI binding (binding-cli): argv to `{operation, arguments}`, the envelope or the NDJSON stream on stdout, exit
 * 0, 1 or 2 from `ok` and `error.refused`. The argv grammar of ATIP-0033 2 (long options joined or separate, declared shorts,
 * operands by `cli.position`, comma lists, counts, `--`), `--input` from inline JSON, a file or stdin, merged with argv
 * (ATIP-0034 3) or run as a batch (ATIP-0047 2), `cli.env`, `--help` and `--version`, and text mode for a person.
 */
import { readFile } from "node:fs/promises";
import type { CatalogOperation } from "./catalog.ts";
import { type FailureDetails, UndeclaredFailure } from "./codes.ts";
import { type Envelope, failureEnvelope, failureOf, schemaVersionOf, unresolved } from "./core.ts";
import { splitFieldList } from "./fields.ts";
import { compact, isJsonObject, type Json, type JsonObject, sameJson, setMember } from "./json.ts";
import { CONTROL_ARGUMENTS, type CliFacts, splitId } from "./operation.ts";
import type { Tool } from "./tool.ts";

/** What the CLI reads and writes; `processIo()` is the process's own. */
export interface CliIo {
  readonly env: Readonly<Record<string, string | undefined>>;
  readonly stdinIsTty: boolean;
  readStdin(): Promise<Uint8Array>;
  readFile(path: string): Promise<Uint8Array>;
  stdout(chunk: string | Uint8Array): void;
  stderr(chunk: string): void;
}

/** The process's stdin, stdout, stderr, environment and file system. */
export const processIo = (): CliIo => ({
  env: process.env,
  stdinIsTty: process.stdin.isTTY === true,
  readStdin: async () => {
    const chunks: Array<Uint8Array> = [];
    for await (const chunk of process.stdin) chunks.push(chunk as Uint8Array);
    return Buffer.concat(chunks);
  },
  readFile: async (path) => readFile(path),
  stdout: (chunk) => process.stdout.write(chunk),
  stderr: (chunk) => process.stderr.write(chunk),
});

type Argument = CatalogOperation["arguments"][number] & { readonly cli?: CliFacts };

const NAME = /^[a-z][a-z0-9]*(-[a-z0-9]+)*$/;
const INTEGER = /^-?(0|[1-9][0-9]*)$/;
const NUMBER = /^-?(0|[1-9][0-9]*)(\.[0-9]+)?([eE][+-]?[0-9]+)?$/;

const kebab = (name: string) => name.replace(/[A-Z]/g, (c) => `-${c.toLowerCase()}`);
const camel = (name: string) => name.replace(/-([a-z0-9])/g, (_, c: string) => c.toUpperCase());

/** A CLI refusal before the operation runs: its envelope, exit 2. */
class Refusal {
  constructor(
    readonly code: string,
    readonly details: FailureDetails,
  ) {}
}
const syntax = (message: string): Refusal =>
  new Refusal("INPUT_INVALID", { message, reason: "SYNTAX", field: "" });

/** One argv word as the argument's value (ATIP-0033 2.3); an integer that does not parse stays a string for the core to refuse. */
const convert = (argument: Argument, word: string, field: string): Json => {
  const type = argument.valueType ?? "string";
  if (type === "integer") return INTEGER.test(word) ? Number(word) : word;
  if (type === "number")
    return NUMBER.test(word) && Number.isFinite(Number(word)) ? Number(word) : word;
  if (type === "json") {
    let value: unknown;
    try {
      value = JSON.parse(word);
    } catch {
      throw new Refusal("INPUT_INVALID", {
        message: `${argument.name} must be JSON`,
        reason: "INVALID_VALUE",
        field,
      });
    }
    if (value === null)
      throw new Refusal("INPUT_INVALID", {
        message: `${argument.name} must not be null`,
        reason: "INVALID_VALUE",
        field,
      });
    return value as Json;
  }
  return word;
};

/** Puts one argv or `env` value of `argument` into `document`: comma lists split, repeats appended (ATIP-0033 3.2). */
const put = (document: Record<string, Json>, argument: Argument, word: string): void => {
  const name = argument.name;
  if (name === "fields") {
    const paths = splitFieldList(word);
    if (paths === undefined)
      throw new Refusal("INPUT_INVALID", {
        message: `--fields: a bracketed key is not closed`,
        reason: "INVALID_VALUE",
        field: "/fields",
      });
    document[name] = [...((document[name] as ReadonlyArray<Json> | undefined) ?? []), ...paths];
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
    throw new Refusal("INPUT_INVALID", {
      message: `--${name}: a bracketed key is not closed`,
      reason: "INVALID_VALUE",
      field: `/${name}`,
    });
  const before = (document[name] as ReadonlyArray<Json> | undefined)?.length ?? 0;
  const empty = pieces.findIndex((piece) => piece === "");
  if (argument.cli?.commaList === true && empty >= 0)
    throw new Refusal("INPUT_INVALID", {
      message: `${name} has an empty item`,
      reason: "INVALID_VALUE",
      field: `/${name}/${before + empty}`,
    });
  const values = pieces.map((piece, index) =>
    convert(argument, piece, argument.repeatable ? `/${name}/${before + index}` : `/${name}`),
  );
  if (argument.repeatable)
    document[name] = [...((document[name] as ReadonlyArray<Json> | undefined) ?? []), ...values];
  else if (Object.hasOwn(document, name)) throw syntax(`${name} is given twice`);
  else document[name] = values[0] as Json;
};

interface Parsed {
  readonly document: Record<string, Json>;
  readonly input?: string;
  readonly help: boolean;
  readonly version: boolean;
}

/** The options and operands after the command words (ATIP-0033 2). */
const parseOptions = (
  id: string,
  args: ReadonlyArray<Argument>,
  argv: ReadonlyArray<string>,
): Parsed => {
  const document: Record<string, Json> = {};
  const operands: Array<string> = [];
  let input: string | undefined;
  let help = false;
  let version = false;
  for (let index = 0; index < argv.length; index++) {
    const word = argv[index] as string;
    if (word === "--") {
      operands.push(...argv.slice(index + 1));
      break;
    }
    if (word === "--json") continue;
    if (word === "--help" || word === "-h") {
      help = true;
      continue;
    }
    if (word === "--version" || word === "-V") {
      version = true;
      continue;
    }
    const valueOf = (joined: string | undefined, flag: string): string => {
      if (joined !== undefined) return joined;
      const next = argv[index + 1];
      if (next === undefined || (next.startsWith("-") && next !== "-"))
        throw syntax(`${flag} takes a value`);
      index += 1;
      return next;
    };
    if (word.startsWith("--")) {
      const equals = word.indexOf("=");
      const flag = equals < 0 ? word.slice(2) : word.slice(2, equals);
      const joined = equals < 0 ? undefined : word.slice(equals + 1);
      if (!NAME.test(flag)) throw syntax("a word that starts with -- is no option name");
      if (flag === "input") {
        if (input !== undefined) throw syntax("--input is given twice");
        input = valueOf(joined, "--input");
        continue;
      }
      const name = camel(flag);
      const argument = args.find(
        (candidate) => candidate.name === name && candidate.cli?.position === undefined,
      );
      if (argument === undefined) {
        // an option the operation does not have: the core refuses it by name, with what it expects
        document[name] = joined ?? true;
        continue;
      }
      if (argument.valueType === "boolean" || argument.cli?.count === true) {
        if (joined !== undefined) throw syntax(`--${flag} takes no value`);
        document[name] =
          argument.cli?.count === true ? ((document[name] as number | undefined) ?? 0) + 1 : true;
      } else put(document, argument, valueOf(joined, `--${flag}`));
      continue;
    }
    if (word.startsWith("-") && word !== "-") {
      const argument = args.find(
        (candidate) => candidate.cli?.short !== undefined && `-${candidate.cli.short}` === word,
      );
      if (argument === undefined) throw syntax(`a short option that ${id} does not have`);
      if (argument.valueType === "boolean" || argument.cli?.count === true)
        document[argument.name] =
          argument.cli?.count === true
            ? ((document[argument.name] as number | undefined) ?? 0) + 1
            : true;
      else put(document, argument, valueOf(undefined, word));
      continue;
    }
    operands.push(word);
  }
  const positional = args
    .filter((argument) => argument.cli?.position !== undefined)
    .toSorted((a, b) => (a.cli?.position ?? 0) - (b.cli?.position ?? 0));
  if (id === "schema" && operands.length > 1)
    operands.splice(0, operands.length, operands.join("."));
  for (const argument of positional) {
    if (operands.length === 0) break;
    if (argument.cli?.variadic === true)
      for (const word of operands.splice(0)) put(document, argument, word);
    else put(document, argument, operands.shift() as string);
  }
  if (operands.length > 0) throw syntax("an operand the operation does not take");
  return { document, ...(input === undefined ? {} : { input }), help, version };
};

/** The values of a `--input` source (ATIP-0034 1 and 2, ATIP-0047 1.1): one document, or a batch (an array or NDJSON). */
const parseInput = (
  text: string,
): { readonly document: JsonObject } | { readonly batch: ReadonlyArray<Json> } => {
  if (text.trim() === "")
    throw new Refusal("INPUT_INVALID", {
      message: "the --input source is empty",
      reason: "EMPTY",
      field: "",
    });
  let whole: unknown;
  try {
    whole = JSON.parse(text);
  } catch {
    const values: Array<Json> = [];
    for (const line of text.split("\n").filter((row) => row.trim() !== "")) {
      try {
        values.push(JSON.parse(line) as Json);
      } catch {
        throw new Refusal("INPUT_INVALID", {
          message: "the --input value is not JSON",
          reason: "NOT_JSON",
          field: "",
        });
      }
    }
    // the whole is not one JSON value and every line is: an NDJSON batch; an element that is no object is refused by the caller (ATIP-0047 1.2)
    return { batch: values };
  }
  if (Array.isArray(whole)) return { batch: whole as ReadonlyArray<Json> };
  if (!isJsonObject(whole))
    throw new Refusal("INPUT_INVALID", {
      message: "the --input value is not an object",
      reason: "NOT_OBJECT",
      field: "",
    });
  return { document: whole };
};

/** A document's control arguments are refused: they are flags only (ATIP-0034 3.1). */
const controlInDocument = (document: Json, prefix: string): void => {
  if (!isJsonObject(document)) return;
  const key = Object.keys(document).find((name) =>
    (CONTROL_ARGUMENTS as ReadonlyArray<string>).includes(name),
  );
  if (key !== undefined)
    throw new Refusal("INPUT_INVALID", {
      message: `${key} is a control argument: give it as --${kebab(key)}`,
      reason: "CONTROL_IN_DOCUMENT",
      field: `${prefix}/${key}`,
    });
};

/** The help text of the root, a collection or an operation (ATIP-0035 1); its first line points agents to `schema`. */
const helpText = (tool: Tool, id: string, operation: CatalogOperation | undefined): string => {
  const catalog = tool.catalog("cli");
  const pointer = `Agents: run \`${tool.name} schema --json\` for every operation, argument and error${
    catalog.level === "L2"
      ? `; \`${tool.name} skills list\` and \`${tool.name} skills get <ID>\` for the guides`
      : ""
  }.`;
  const lines = [pointer, ""];
  if (operation !== undefined) {
    const args = operation.arguments as ReadonlyArray<Argument>;
    const operands = args
      .filter((argument) => argument.cli?.position !== undefined)
      .map((argument) => `<${argument.cli?.valueName ?? argument.name.toUpperCase()}>`);
    lines.push(
      `Usage: ${tool.name} ${id.split(".").join(" ")} ${[...operands, "[OPTIONS]"].join(" ")}`,
      "",
      operation.document["summary"] as string,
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
      lines.push(`  ${flag}`, `      ${"help" in argument ? argument.help : ""}`);
    }
    lines.push(
      "  --input <JSON|FILE|->",
      "      The input document as JSON",
      "  --json",
      "      Print the envelope",
    );
  } else if (id === "") {
    lines.push(
      `Usage: ${tool.name} <COMMAND> [OPTIONS]`,
      `       ${tool.name} <COLLECTION> <COMMAND> [OPTIONS]`,
      "",
    );
    for (const entry of catalog.tree["operations"] as ReadonlyArray<JsonObject>)
      if (!(entry["operation"] as string).includes("."))
        lines.push(`  ${entry["operation"] as string}  ${entry["summary"] as string}`);
    for (const entry of (catalog.tree["collections"] as ReadonlyArray<JsonObject> | undefined) ??
      [])
      lines.push(`  ${entry["collection"] as string}  ${entry["summary"] as string}`);
  } else {
    const collection = catalog.collections.get(id) as JsonObject;
    lines.push(
      `Usage: ${tool.name} ${id} <COMMAND> [OPTIONS]`,
      "",
      collection["summary"] as string,
      "",
    );
    for (const entry of collection["operations"] as ReadonlyArray<JsonObject>)
      lines.push(`  ${splitId(entry["operation"] as string).verb}  ${entry["summary"] as string}`);
  }
  return `${lines.join("\n")}\n`;
};

const exitOf = (envelope: Envelope): number => {
  if (envelope["ok"] === true) return 0;
  const error = envelope["error"];
  return isJsonObject(error) && error["refused"] === true ? 2 : 1;
};

/** Writes an envelope: one compact line in JSON mode; in text mode `data` for a person and the error on stderr. */
const writeEnvelope = (
  tool: Tool,
  io: CliIo,
  json: boolean,
  envelope: Envelope,
  operation?: CatalogOperation,
): number => {
  const exit = exitOf(envelope);
  if (json) {
    io.stdout(`${compact(envelope)}\n`);
    return exit;
  }
  const data = envelope["data"];
  if (data !== undefined && exit !== 2) {
    const id = operation?.document["operation"];
    const text = operation?.definition?.spec.text;
    if (id === "skills.get" && isJsonObject(data)) io.stdout(String(data["text"]));
    else if (text !== undefined) io.stdout(text(data as never));
    else io.stdout(`${JSON.stringify(data, null, 2)}\n`);
  }
  const error = envelope["error"];
  if (isJsonObject(error)) {
    io.stderr(`${tool.name}: ${String(error["message"])}\n`);
    const hint = error["hint"];
    if (isJsonObject(hint) && typeof hint["text"] === "string")
      io.stderr(`hint: ${hint["text"]}\n`);
  }
  return exit;
};

/**
 * Runs one command line (`argv` without the tool name) and returns its exit status (ATIP-0011 1.1). JSON mode is
 * `--json` anywhere before `--` (ATIP-0010 1.4).
 */
export const runCli = async (
  tool: Tool,
  argv: ReadonlyArray<string>,
  io: CliIo = processIo(),
): Promise<number> => {
  const dashes = argv.indexOf("--");
  const json = (dashes < 0 ? argv : argv.slice(0, dashes)).includes("--json");
  const core = tool.core;
  const catalog = tool.catalog("cli");
  // an undeclared failure is written through `io`; a thrown defect stays silent on the CLI
  const defect = (error: unknown): void => {
    if (error instanceof UndeclaredFailure) io.stderr(`${error.message}\n`);
  };
  const refuse = (operation: CatalogOperation | undefined, refusal: Refusal): number =>
    writeEnvelope(
      tool,
      io,
      json,
      failureEnvelope(
        core,
        operation?.document["operation"] as string | undefined,
        operation === undefined ? "1.0" : schemaVersionOf(operation),
        failureOf(refusal.code, refusal.details),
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
    return writeEnvelope(tool, io, json, unresolved(core, catalog, id));
  const operation = catalog.operations.get(id);
  const rest = argv.slice(index);
  const wantsHelp = rest.some(
    (word, at) => (word === "--help" || word === "-h") && (dashes < 0 || index + at < dashes),
  );
  const wantsVersion = rest.some(
    (word, at) => (word === "--version" || word === "-V") && (dashes < 0 || index + at < dashes),
  );
  if (operation === undefined) {
    if (wantsHelp || wantsVersion) {
      if (!json) {
        io.stdout(wantsVersion ? `${tool.name} ${tool.version}\n` : helpText(tool, id, undefined));
        return 0;
      }
      return refuse(
        undefined,
        new Refusal("INPUT_INVALID", {
          message: wantsHelp
            ? "--help prints text for a person"
            : "--version prints text for a person",
          field: "",
          hint: wantsHelp
            ? {
                text: "use schema for machine-readable self-description",
                operation: "schema",
                ...(id === "" ? {} : { arguments: { collection: id } }),
              }
            : { text: `run ${tool.name} --version, or read meta.toolVersion` },
        }),
      );
    }
    return writeEnvelope(tool, io, json, unresolved(core, catalog, id));
  }
  try {
    const args = operation.arguments as ReadonlyArray<Argument>;
    const parsed = parseOptions(id, args, rest);
    if (parsed.help || parsed.version) {
      if (!json) {
        io.stdout(
          parsed.version ? `${tool.name} ${tool.version}\n` : helpText(tool, id, operation),
        );
        return 0;
      }
      throw new Refusal("INPUT_INVALID", {
        message: parsed.help
          ? "--help prints text for a person"
          : "--version prints text for a person",
        field: "",
        hint: parsed.help
          ? {
              text: "use schema for machine-readable self-description",
              operation: "schema",
              arguments: { operation: id },
            }
          : { text: `run ${tool.name} --version, or read meta.toolVersion` },
      });
    }
    const explicit = parsed.document;
    const document: Record<string, Json> = { ...explicit };
    let bytes: number | undefined;
    if (parsed.input !== undefined) {
      const source = parsed.input;
      let raw: Uint8Array;
      if (source.startsWith("{") || source.startsWith("[")) raw = new TextEncoder().encode(source);
      else if (source === "")
        throw new Refusal("INPUT_INVALID", {
          message: "the --input value is empty",
          reason: "EMPTY",
          field: "",
        });
      else if (source === "-") {
        if (io.stdinIsTty)
          throw new Refusal("INPUT_INVALID", {
            message: "--input - reads stdin, which is a terminal",
            reason: "STDIN_TTY",
            field: "",
          });
        raw = await io.readStdin();
      } else {
        try {
          raw = await io.readFile(source);
        } catch {
          throw new Refusal("INPUT_INVALID", {
            message: "cannot read the --input source",
            reason: "UNREADABLE",
            field: "",
          });
        }
      }
      const max = (operation.document["input"] as JsonObject)["maxBytes"] as number;
      if (raw.length > max)
        throw new Refusal("INPUT_TOO_LARGE", {
          message: `the --input source is ${raw.length} bytes, over input.maxBytes ${max}`,
          reason: "TOO_MANY_BYTES",
          field: "",
        });
      bytes = raw.length;
      const read = parseInput(new TextDecoder().decode(raw));
      if ("batch" in read) {
        if ((operation.document["input"] as JsonObject)["batch"] !== true)
          throw new Refusal("INPUT_INVALID", {
            message: `${id} takes one input document, not a batch`,
            reason: "BATCH_UNSUPPORTED",
            field: "",
          });
        read.batch.forEach((item, at) => {
          if (!isJsonObject(item))
            throw new Refusal("INPUT_INVALID", {
              message: `item ${at} is not an object`,
              reason: "NOT_OBJECT",
              field: `/${at}`,
            });
          controlInDocument(item, `/${at}`);
        });
        if (Object.keys(explicit).length > 0)
          throw syntax("a batch takes its arguments from --input only");
        const report = await tool.handleBatch(id, read.batch, { defect });
        return writeEnvelope(tool, io, json, report, operation);
      }
      controlInDocument(read.document, "");
      for (const [name, value] of Object.entries(read.document)) {
        if (Object.hasOwn(explicit, name) && !sameJson(explicit[name], value))
          throw new Refusal("INPUT_CONFLICT", {
            message: "an argument is given twice with different values",
            field: `/${name}`,
          });
        setMember(document, name, value);
      }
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
      else put(document, argument, value);
      filled.push(argument.name);
    }
    const answer = await tool.handle(
      "cli",
      { operation: id, arguments: document },
      { filled, defect, ...(bytes === undefined ? {} : { bytes }) },
    );
    if (answer.kind === "envelope")
      return writeEnvelope(tool, io, json, answer.envelope, operation);
    let last: JsonObject | undefined;
    for await (const line of answer.lines) {
      last = line;
      if (json) io.stdout(`${compact(line)}\n`);
      else if (line["type"] === "event") io.stdout(`${compact(line["data"])}\n`);
    }
    const result = (last?.["result"] ?? {}) as Envelope;
    return json ? exitOf(result) : writeEnvelope(tool, io, false, result, operation);
  } catch (error) {
    if (error instanceof Refusal) return refuse(operation, error);
    throw error;
  }
};
