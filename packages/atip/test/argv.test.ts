/**
 * Malformed argv on the CLI (ATIP-0033 2.4, 2.5): each case has one code, reason, `field` and exit status, and of
 * several faults the answer is the first in one fixed order.
 */
import { Effect } from "effect";
import { describe, expect, test } from "bun:test";
import { renderCliStep, runCli } from "../src/index.ts";
import { acme } from "./acme.ts";
import { noFile, told } from "./support.ts";

const tool = acme();

const cli = async (argv: ReadonlyArray<string>) => {
  let stdout = "";
  let stderr = "";
  const exit = await Effect.runPromise(
    runCli(tool, argv, {
      env: {},
      stdinIsTty: false,
      readStdin: Effect.sync(() => new Uint8Array()),
      readFile: noFile,
      stdout: told((chunk) => {
        stdout += typeof chunk === "string" ? chunk : new TextDecoder().decode(chunk);
      }),
      stderr: told((chunk) => {
        stderr += chunk;
      }),
    }),
  );
  const envelope = () => JSON.parse(stdout) as { data?: unknown; error?: Record<string, unknown> };
  return { exit, stdout, stderr, envelope };
};

/** Splits a command line at spaces and asks for the envelope; `--json` goes first so that `--` cannot hide it. */
const refusal = async (line: string) => {
  const run = await cli(["--json", ...line.split(" ")]);
  const error = run.envelope().error ?? {};
  return { exit: run.exit, code: error["code"], reason: error["reason"], field: error["field"] };
};

const syntax = { exit: 2, code: "INPUT_INVALID", reason: "SYNTAX", field: "" };
const unknown = (field: string) => ({
  exit: 2,
  code: "INPUT_INVALID",
  reason: "UNKNOWN_ARGUMENT",
  field,
});

describe("one fault (ATIP-0033 2.4)", () => {
  test.each([
    // value missing
    "members list --team",
    "members list -t",
    "members list --team --all",
    "members list --team --",
    "members list --input",
    // value on a switch
    "members list -t core --all=true",
    "members list -t core --all=",
    "build --verbose=1",
    "members list -t core --json=true",
    "members list -t core --help=1",
    "members list -t core --version=",
    // option repeated
    "members list -t core --team ops",
    "members list --team core --team core",
    'members list --input={"team":"core"} --input={"team":"core"}',
    // not an option
    "members list -t core --=x",
    "members list -t core --Team x",
    "members list -t core -xyz",
    "members list -t=core",
    "members list -t core -h=1",
    // operand beyond the positions
    "members get 7 8",
    "members get 7 -- 8",
    "members list -t core -- --team ops",
    "schema members get",
  ])("%s is SYNTAX", async (line) => {
    expect(await refusal(line)).toEqual(syntax);
  });

  test.each([
    ["members list -t core --bogus-xyz", "members.list", "/bogusXyz"],
    ["members list -t core --bogus-xyz=1", "members.list", "/bogusXyz"],
    ["members list -t core --tea x", "members.list", "/tea"],
    ["members list -t core -x", "members.list", "/x"],
    ["members get --id 7", "members.get", "/id"],
  ])("%s is UNKNOWN_ARGUMENT with what the operation declares", async (line, id, field) => {
    const run = await cli([...line.split(" "), "--json"]);
    const declared = tool.catalog("cli").operations.get(id)?.arguments;
    expect(run.exit).toBe(2);
    expect(run.envelope().error).toMatchObject({
      code: "INPUT_INVALID",
      reason: "UNKNOWN_ARGUMENT",
      field,
      expected: declared?.map((argument) => argument.name),
      hint: { operation: "schema", arguments: { operation: id } },
    });
  });

  test("without --json a value joined to --json is refused in text", async () => {
    const run = await cli(["members", "list", "-t", "core", "--json=true"]);
    expect(run.exit).toBe(2);
    expect(run.stdout).toBe("");
    expect(run.stderr).toContain("--json takes no value");
  });

  test("a boolean or --json given again means what it means once", async () => {
    const once = await cli(["members", "list", "-t", "core", "--all", "--json"]);
    const twice = await cli([
      "members",
      "list",
      "-t",
      "core",
      "--all",
      "--all",
      "--json",
      "--json",
    ]);
    expect(twice.exit).toBe(0);
    expect(twice.envelope().data).toEqual(once.envelope().data);
  });

  test("an element after -- that has a position is that operand", async () => {
    const run = await cli(["members", "get", "--json", "--", "--full"]);
    expect(run.exit).toBe(2);
    expect(run.envelope().error).toMatchObject({ code: "MEMBER_NOT_FOUND", field: "/id" });
  });

  test("schema takes the dotted id", async () => {
    const run = await cli(["schema", "members.get", "--json"]);
    expect(run.exit).toBe(0);
    expect(run.envelope().data).toMatchObject({ kind: "operation", operation: "members.get" });
  });
});

describe("several faults (ATIP-0033 2.5)", () => {
  test.each(["--bogus", "members --bogus"])(
    "%s names no operation, whatever else argv holds",
    async (line) => {
      expect(await refusal(line)).toMatchObject({ exit: 2, code: "OPERATION_REQUIRED" });
    },
  );

  test.each([
    // a required argument is missing too
    "members list --bogus",
    // a word the id refuses follows
    "members get --bogus a.b/c",
    // a value is missing later
    "members list --bogus --team",
    // the --input file cannot be read
    "members list --input nope.json --bogus",
    // a fault of an element comes before the count of operands
    "members get 7 8 --bogus",
    // the first element at fault answers
    "members list --bogus --all=true",
  ])("%s is UNKNOWN_ARGUMENT", async (line) => {
    expect(await refusal(line)).toEqual(unknown("/bogus"));
  });

  test("an undeclared option is the whole answer, a missing argument is not listed beside it", async () => {
    const run = await cli(["members", "list", "--bogus", "--json"]);
    expect(run.envelope().error).not.toHaveProperty("details");
  });

  test.each([
    "members list --input={ --team",
    "members list --all=true --bogus",
    "members get 7 8 --input nope.json",
  ])("%s is SYNTAX", async (line) => {
    expect(await refusal(line)).toEqual(syntax);
  });

  test("a value is converted after the source of --input is read", async () => {
    expect(await refusal("filters test nojson --input nope.json")).toMatchObject({
      reason: "UNREADABLE",
      field: "",
    });
  });

  test("--help with --json is answered before the rest of argv is read", async () => {
    const run = await cli(["members", "list", "--bogus", "--team", "--help", "--json"]);
    expect(run.exit).toBe(2);
    expect(run.envelope().error).toMatchObject({
      code: "INPUT_INVALID",
      field: "",
      hint: { operation: "schema", arguments: { operation: "members.list" } },
    });
    expect(run.envelope().error).not.toHaveProperty("reason");
  });
});

describe("rendered steps (ATIP-0034 4)", () => {
  test("the operand form and the --input form of a step are answered alike", async () => {
    const operand = await cli(
      renderCliStep(tool.catalog("cli"), { operation: "members.get", arguments: { id: "7" } }),
    );
    const input = await cli(["members", "get", '--input={"id":"7"}', "--json"]);
    expect(operand.exit).toBe(0);
    expect(input.exit).toBe(0);
    expect(input.envelope().data).toEqual(operand.envelope().data);
  });

  test("control arguments as flags beside --input are accepted", async () => {
    const argv = renderCliStep(tool.catalog("cli"), {
      operation: "members.list",
      arguments: { team: "core", limit: 2, fields: ["id", "name"] },
    });
    expect((await cli(argv)).exit).toBe(0);
  });
});
