// The built package as a user loads it: `node smoke.mjs` and `bun smoke.mjs` after `bun run build` (CI runs both).
// It defines the README's `acme` tool from dist/ through the package's own name, once in zod and once in Effect Schema,
// and asks it over the three bindings.
import { strict as assert } from "node:assert";
import { Effect, Schema } from "effect";
import { z } from "zod";
import * as atipRoot from "@monotide/atip";
import {
  defineCollection,
  defineError,
  defineOperation,
  defineTool,
  fetchHandler,
  mcpHandler,
  report,
  runCli,
  toWebHandler,
} from "@monotide/atip";
import * as atipEffect from "@monotide/atip/effect";
import { reserved as effectReserved } from "@monotide/atip/effect";
import * as atipClient from "@monotide/atip/client";
import * as atipGenerate from "@monotide/atip/generate";
import * as atipValidate from "@monotide/atip/validate";
import { envelopeProblems, schemaAnswerProblems } from "@monotide/atip/validate";
import * as atipZod from "@monotide/atip/zod";
import { reserved as zodReserved } from "@monotide/atip/zod";
import expectedExports from "./test/export-surface.json" with { type: "json" };

assert.deepEqual(
  {
    ".": Object.keys(atipRoot).sort(),
    "./validate": Object.keys(atipValidate).sort(),
    "./zod": Object.keys(atipZod).sort(),
    "./effect": Object.keys(atipEffect).sort(),
    "./client": Object.keys(atipClient).sort(),
    "./generate": Object.keys(atipGenerate).sort(),
  },
  expectedExports,
);

const MemberNotFound = defineError({
  code: "MEMBER_NOT_FOUND",
  meaning: "No member has this id",
  fix: "List the members with members.list",
});

const members = defineCollection({ collection: "members", summary: "Members of the roster: get" });

const membersGet = defineOperation(
  {
    operation: "members.get",
    summary: "Show one member",
    effect: "read",
    input: z.object({ id: zodReserved.id }),
    outputs: [report("Member", z.object({ id: z.string(), name: z.string() }))],
    errors: [MemberNotFound],
    examples: [{ id: "7" }],
  },
  ({ input }) =>
    input.id === "7"
      ? Effect.succeed({ id: "7", name: "Ada" })
      : MemberNotFound.fail({ message: `no member has id ${input.id}`, field: "/id" }),
);

const acme = defineTool({
  name: "acme",
  version: "1.0.0",
  level: "L1",
  surface: "v1",
  collections: [members],
  operations: [membersGet],
});

let stdout = "";
const io = {
  env: {},
  stdinIsTty: false,
  readStdin: Effect.succeed(new Uint8Array()),
  readFile: () => Effect.succeed(new Uint8Array()),
  stdout: (chunk) =>
    Effect.sync(() => {
      stdout += chunk;
    }),
  stderr: () => Effect.void,
};
assert.equal(await Effect.runPromise(runCli(acme, ["members", "get", "7", "--json"], io)), 0);
const shown = JSON.parse(stdout);
assert.deepEqual(envelopeProblems(shown), []);
assert.deepEqual(shown.data, { id: "7", name: "Ada" });

stdout = "";
assert.equal(await Effect.runPromise(runCli(acme, ["schema", "members.get", "--json"], io)), 0);
assert.deepEqual(schemaAnswerProblems(JSON.parse(stdout)), []);

const http = toWebHandler(fetchHandler(acme));
const refused = await http(new Request("http://localhost/v1/members/8"));
assert.equal(refused.status, 404);
assert.equal((await refused.json()).error.code, "MEMBER_NOT_FOUND");

const mcp = mcpHandler(acme);
// MCP 2026-07-28 (D52): every request carries its protocol version and the client in params._meta
const listed = await Effect.runPromise(
  mcp.handle({
    jsonrpc: "2.0",
    id: 1,
    method: "tools/list",
    params: {
      _meta: {
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientCapabilities": {},
        "io.modelcontextprotocol/clientInfo": { name: "smoke", version: "1.0.0" },
      },
    },
  }),
);
// the tool has read operations alone, so `read` is the one tool listed, and its `operation` is an enum of them
assert.deepEqual(
  listed.result.tools.map((tool) => tool.name),
  ["read"],
);
assert.deepEqual(listed.result.tools[0].inputSchema.properties.operation.enum, [
  "members.get",
  "schema",
]);
console.log(
  `smoke: ${typeof Bun === "undefined" ? `node ${process.version}` : `bun ${Bun.version}`} ok`,
);

// The same tool in Effect Schema, with reserved arguments from @monotide/atip/effect: the same answers.
const effectAcme = defineTool({
  name: "acme",
  version: "1.0.0",
  level: "L1",
  surface: "v1",
  collections: [members],
  operations: [
    defineOperation(
      {
        operation: "members.get",
        summary: "Show one member",
        effect: "read",
        input: Schema.Struct({ id: effectReserved.id }),
        outputs: [report("Member", Schema.Struct({ id: Schema.String, name: Schema.String }))],
        errors: [MemberNotFound],
        examples: [{ id: "7" }],
      },
      ({ input }) =>
        input.id === "7"
          ? Effect.succeed({ id: "7", name: "Ada" })
          : MemberNotFound.fail({ message: `no member has id ${input.id}`, field: "/id" }),
    ),
  ],
});
stdout = "";
assert.equal(await Effect.runPromise(runCli(effectAcme, ["members", "get", "7", "--json"], io)), 0);
assert.deepEqual(JSON.parse(stdout).data, { id: "7", name: "Ada" });
stdout = "";
assert.equal(await Effect.runPromise(runCli(effectAcme, ["members", "get", "8", "--json"], io)), 2);
assert.equal(JSON.parse(stdout).error.code, "MEMBER_NOT_FOUND");
console.log(
  `smoke (Effect Schema): ${typeof Bun === "undefined" ? `node ${process.version}` : `bun ${Bun.version}`} ok`,
);
