/**
 * A guide's files on MCP (ATIP-0053 1), which the recorded session of examples/mcp/skills.json does not show: the
 * full material as a second file `references/full.md`, and a description YAML would read as more than a string.
 */
import { expect, test } from "bun:test";
import { Effect } from "effect";
import { z } from "zod";
import {
  defineOperation,
  defineTool,
  type GuideSpec,
  type JsonObject,
  mcpHandler,
  report,
} from "../src/index.ts";

const META = {
  "io.modelcontextprotocol/protocolVersion": "2026-07-28",
  "io.modelcontextprotocol/clientCapabilities": {},
};

/** The MCP results of a tool with `guide`. */
const requester = (guide: GuideSpec) => {
  const tool = defineTool({
    name: "notes",
    version: "1.0.0",
    level: "L2",
    surface: "v1",
    operations: [
      defineOperation(
        {
          operation: "ping",
          summary: "Answer pong",
          effect: "read",
          input: z.object({}),
          outputs: [report("Pong", z.object({}))],
          examples: [{}],
        },
        () => Effect.succeed({}),
      ),
    ],
    guides: [guide],
  });
  const mcp = mcpHandler(tool);
  return async (method: string, params: JsonObject = {}) =>
    (
      (await Effect.runPromise(
        mcp.handle({ jsonrpc: "2.0", id: 1, method, params: { ...params, _meta: META } }),
      )) as {
        result: JsonObject;
      }
    )["result"];
};

test("a guide with full material serves it as skill://<id>/references/full.md", async () => {
  const request = requester({
    id: "notes",
    description: "How to use notes",
    text: "Short.",
    full: "Long, with every detail.",
  });
  const skill = await request("skills/get", { uri: "skill://notes" });
  expect((skill["resources"] as ReadonlyArray<JsonObject>).map((file) => file["uri"])).toEqual([
    "skill://notes/SKILL.md",
    "skill://notes/references/full.md",
  ]);
  const read = await request("resources/read", { uri: "skill://notes/references/full.md" });
  expect(read["contents"]).toEqual([
    {
      uri: "skill://notes/references/full.md",
      mimeType: "text/markdown",
      text: "Long, with every detail.",
    },
  ]);
});

test("SKILL.md frontmatter reads back as skills/list's, whatever the description holds", async () => {
  for (const description of [
    "Notes: how to # tag them\nname: other",
    "true",
    "- a list?",
    "ends in a space ",
  ]) {
    const request = requester({ id: "notes", description, text: "Short." });
    const read = await request("resources/read", { uri: "skill://notes/SKILL.md" });
    const text = (read["contents"] as ReadonlyArray<JsonObject>)[0]?.["text"] as string;
    const [, yaml, body] = /^---\n([^]*?)\n---\n\n([^]*)$/u.exec(text) ?? [];
    const listed = ((await request("skills/list"))["skills"] as ReadonlyArray<JsonObject>)[0]?.[
      "frontmatter"
    ];
    expect(Bun.YAML.parse(yaml ?? "")).toEqual(listed as JsonObject);
    expect(listed).toEqual({ name: "notes", description });
    expect(body).toBe("Short.");
  }
});
