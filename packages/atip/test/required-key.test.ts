/**
 * An operation that requires `idempotencyKey` and lists `IDEMPOTENCY_KEY_REQUIRED` refuses a request without the key with
 * that code (ATIP-0043 1 step 10, ATIP-0002 4.2), on every binding and beside other problems of the input document. The
 * tests carry the ids of their scenarios; the crate's are in `crates/atip/tests/required_key.rs`.
 */
import { expect, test } from "bun:test";
import { Effect } from "effect";
import {
  fetchHandler,
  type JsonObject,
  mcpHandler,
  runCli,
  type Tool,
  toWebHandler,
} from "../src/index.ts";
import { isJsonObject } from "../src/json.ts";
import { noFile, told } from "./support.ts";
import { till } from "./till.ts";

const SENTINEL = "s3cr3t-Zq9!Xk";

/** The member `name` of an answer, an object. */
const objectAt = (answer: unknown, name: string): JsonObject => {
  const member = isJsonObject(answer) ? answer[name] : undefined;
  if (!isJsonObject(member)) throw new Error(`the answer has no object ${name}`);
  return member;
};

/** A `charge` on HTTP: the status and the envelope. */
const http = async (tool: Tool, body: JsonObject, key?: string) => {
  const response = await toWebHandler(fetchHandler(tool, { base: "/api" }))(
    new Request("http://till.test/api/v1/charge", {
      method: "POST",
      headers: {
        "content-type": "application/json",
        ...(key === undefined ? {} : { "idempotency-key": JSON.stringify(key) }),
      },
      body: JSON.stringify(body),
    }),
  );
  const answer: unknown = await response.json();
  return { status: response.status, answer };
};

const cli = async (tool: Tool, argv: ReadonlyArray<string>) => {
  let out = "";
  const exit = await Effect.runPromise(
    runCli(tool, [...argv, "--json"], {
      env: {},
      stdinIsTty: false,
      readStdin: Effect.sync(() => new Uint8Array()),
      readFile: noFile,
      stdout: told((chunk) => {
        out += String(chunk);
      }),
      stderr: () => Effect.void,
    }),
  );
  return { exit, error: objectAt(JSON.parse(out), "error") };
};

/** The result of a `tools/call` of the operation on MCP. */
const mcp = async (tool: Tool, name: "read" | "write", operation: string, args: JsonObject) => {
  const reply = await Effect.runPromise(
    mcpHandler(tool).handle({
      jsonrpc: "2.0",
      id: 1,
      method: "tools/call",
      params: {
        name,
        arguments: { operation, arguments: args },
        _meta: {
          "io.modelcontextprotocol/protocolVersion": "2026-07-28",
          "io.modelcontextprotocol/clientCapabilities": {},
        },
      },
    }),
  );
  const result = objectAt(reply, "result");
  return { isError: result["isError"], answer: objectAt(result, "structuredContent") };
};

const REFUSED = {
  code: "IDEMPOTENCY_KEY_REQUIRED",
  message: "idempotencyKey is required",
  field: "/idempotencyKey",
  hint: { text: "give the idempotencyKey" },
  retryable: false,
  refused: true,
};
const KEY_ITEM = {
  code: "IDEMPOTENCY_KEY_REQUIRED",
  message: "idempotencyKey is required",
  field: "/idempotencyKey",
};

test("idempotency.required-key.01: a request without the key is refused with the tool's code, 400 on HTTP and exit 2 on the CLI", async () => {
  const { tool, world } = till();
  const { status, answer } = await http(tool, { amount: 5 });
  expect(status).toBe(400);
  expect(objectAt(answer, "error")).toEqual(REFUSED);
  expect(await cli(tool, ["charge", "--amount=5"])).toEqual({ exit: 2, error: REFUSED });
  expect(world.charged).toBe(0);
});

test("idempotency.required-key.02: an operation that does not list the code answers a missing argument as before", async () => {
  const { tool } = till({ listed: false });
  const { status, answer } = await http(tool, { amount: 5 });
  expect(status).toBe(422);
  expect(objectAt(answer, "error")).toEqual({
    ...REFUSED,
    code: "INPUT_INVALID",
    reason: "MISSING_ARGUMENT",
    expected: ["amount", "idempotencyKey", "note"],
  });
});

test("idempotency.required-key.03: a request with the key runs", async () => {
  const { tool, world } = till();
  expect((await http(tool, { amount: 5 }, "k-1")).status).toBe(200);
  expect(world.charged).toBe(1);
});

test("idempotency.required-key.04: behind another problem the refusal keeps the first one's code, and each item has its own", async () => {
  const { status, answer } = await http(till().tool, {});
  expect(status).toBe(422);
  expect(objectAt(answer, "error")).toEqual({
    code: "INPUT_INVALID",
    reason: "MISSING_ARGUMENT",
    message: "the request has 2 problems",
    field: "/amount",
    expected: ["amount", "idempotencyKey", "note"],
    details: [
      {
        code: "INPUT_INVALID",
        reason: "MISSING_ARGUMENT",
        message: "amount is required",
        field: "/amount",
      },
      KEY_ITEM,
    ],
    retryable: false,
    refused: true,
  });
});

test("idempotency.required-key.05: ahead of other problems the key gives the code, the others keep code and reason, and no value is repeated", async () => {
  const { status, answer } = await http(till().tool, { amount: SENTINEL, nope: SENTINEL });
  expect(status).toBe(400);
  const error = objectAt(answer, "error");
  expect(error).toMatchObject({
    code: "IDEMPOTENCY_KEY_REQUIRED",
    message: "the request has 3 problems",
    field: "/idempotencyKey",
    details: [
      KEY_ITEM,
      {
        code: "INPUT_INVALID",
        reason: "UNKNOWN_ARGUMENT",
        field: "/nope",
        expected: ["amount", "idempotencyKey", "note"],
      },
      { code: "INPUT_INVALID", reason: "INVALID_VALUE", field: "/amount" },
    ],
  });
  expect(error).not.toHaveProperty("reason");
  expect(JSON.stringify(error)).not.toContain(SENTINEL);
});

test("idempotency.required-key.06: an item of a CLI batch without the key is refused at its index before any item runs", async () => {
  const { tool, world } = till();
  const items = [{ amount: 1, idempotencyKey: "k-1" }, { amount: 2 }];
  const { exit, error } = await cli(tool, ["charge", `--input=${JSON.stringify(items)}`]);
  expect(exit).toBe(2);
  expect(error).toMatchObject({
    code: "IDEMPOTENCY_KEY_REQUIRED",
    field: "/1/idempotencyKey",
    refused: true,
  });
  expect(world.charged).toBe(0);
});

test("idempotency.required-key.07: schema, its Input and the OpenAPI header say that the key is required, and tools/list names the operation", async () => {
  const { tool } = till();
  for (const binding of ["cli", "http", "mcp"] as const) {
    const operation = tool.catalog(binding).operations.get("charge");
    expect(operation?.document.arguments).toContainEqual({
      name: "idempotencyKey",
      required: true,
      domain: { pattern: "^[!-~]{1,255}$" },
      help: "The key of the charge",
    });
    expect(operation?.document.errors).toEqual(["IDEMPOTENCY_KEY_REQUIRED"]);
    expect(operation?.schemas.schemas.Input.required).toEqual(["amount", "idempotencyKey"]);
  }
  const shown = objectAt(
    (await mcp(tool, "read", "schema", { operation: "charge" })).answer,
    "data",
  );
  expect(shown["errors"]).toEqual(["IDEMPOTENCY_KEY_REQUIRED"]);
  expect(shown["arguments"]).toContainEqual(
    expect.objectContaining({ name: "idempotencyKey", required: true }),
  );
  // the input schema of a tool lists operations, never their arguments (ATIP-0040 4.1): the caller reads `schema`
  const write = tool.toolsList().find((listed) => listed["name"] === "write");
  expect(write).toMatchObject({
    inputSchema: { properties: { operation: { enum: ["charge"] } } },
  });
  expect(tool.openApi()).toMatchObject({
    paths: {
      "/v1/charge": {
        post: {
          parameters: [{ name: "Idempotency-Key", in: "header", required: true }],
          responses: { "400": expect.anything() },
        },
      },
    },
  });
});

test("idempotency.required-key.09: an MCP server that gives the key shows neither the argument nor the code and runs without one", async () => {
  const { tool, world } = till({ fills: true });
  const shown = await mcp(tool, "read", "schema", { operation: "charge", schemas: true });
  const document = await mcp(tool, "read", "schema", { operation: "charge" });
  for (const { answer } of [shown, document]) {
    expect(answer["ok"]).toBe(true);
    expect(JSON.stringify(answer)).not.toContain("idempotencyKey");
    expect(JSON.stringify(answer)).not.toContain("IDEMPOTENCY_KEY_REQUIRED");
  }
  expect((await mcp(tool, "write", "charge", { amount: 5 })).answer["ok"]).toBe(true);
  expect(world.charged).toBe(1);
  // the other bindings of the same tool still ask for it
  expect(objectAt((await http(tool, { amount: 5 })).answer, "error")).toEqual(REFUSED);
});

test("idempotency.required-key.10: an MCP server that does not give the key answers the code", async () => {
  const { tool, world } = till();
  const { isError, answer } = await mcp(tool, "write", "charge", { amount: 5 });
  expect(isError).toBe(true);
  expect(objectAt(answer, "error")).toEqual(REFUSED);
  expect(world.charged).toBe(0);
});
