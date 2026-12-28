/**
 * Which monitor answers a `taskId` (ATIP-0055 2.4), beyond what the recorded session of examples/mcp/tasks.json
 * shows: a task is the first monitor answer that carries `meta.work` with that id, and a monitor that could not look
 * makes the id unreachable, never unknown.
 */
import { expect, test } from "bun:test";
import { Effect } from "effect";
import { z } from "zod";
import {
  answer,
  defineCollection,
  defineError,
  defineOperation,
  defineTool,
  type JsonObject,
  type McpHandler,
  mcpHandler,
  report,
} from "../src/index.ts";
import { reserved } from "../src/zod.ts";

const META = {
  "io.modelcontextprotocol/protocolVersion": "2026-07-28",
  "io.modelcontextprotocol/clientCapabilities": {
    extensions: { "io.modelcontextprotocol/tasks": {} },
  },
};
const WORK = { createdAt: "2026-12-01T09:00:00Z", updatedAt: "2026-12-01T09:00:00Z" };
const QueueUnavailable = defineError({
  code: "QUEUE_UNAVAILABLE",
  meaning: "The queue does not answer",
  fix: "Repeat later",
});
const WorkNotFound = defineError({
  code: "WORK_NOT_FOUND",
  meaning: "No work of the caller has this id",
  fix: "Use an id the caller was given",
});

/** A collection whose `create` accepts work that `get` monitors (given the work id and the caller), with `extra` operations besides. */
const workCollection = (
  name: string,
  get: (id: string, caller: string | undefined) => Effect.Effect<unknown, unknown>,
  extra: ReadonlyArray<ReturnType<typeof defineOperation>> = [],
) => ({
  collection: defineCollection({ collection: name, summary: `Work of ${name}: create, get` }),
  operations: [
    defineOperation(
      {
        operation: `${name}.create`,
        summary: `Start a ${name} work`,
        effect: "write",
        idempotency: "appends",
        async: { monitor: `${name}.get` },
        input: z.object({}),
        outputs: [report("Accepted", z.object({ id: z.string() }))],
        examples: [{}],
      },
      () => Effect.succeed(answer({ id: "w1" }, { work: { id: "w1", ...WORK } })),
    ),
    defineOperation(
      {
        operation: `${name}.get`,
        summary: `Show a ${name} work`,
        effect: "read",
        input: z.object({ id: reserved.id, wait: reserved.wait, timeout: reserved.timeout }),
        outputs: [report("Status", z.object({ id: z.string() }))],
        errors: [QueueUnavailable, WorkNotFound],
        examples: [{ id: "w1" }],
      },
      ({ call, input }) => get(input.id, call.caller) as Effect.Effect<{ id: string }, never>,
    ),
    ...extra,
  ],
});

const tool = (...parts: ReadonlyArray<ReturnType<typeof workCollection>>) =>
  defineTool({
    name: "works",
    version: "1.0.0",
    level: "L2",
    surface: "v1",
    collections: parts.map((part) => part.collection),
    operations: parts.flatMap((part) => part.operations),
    guides: [
      {
        id: "works",
        description: "How to follow the work",
        text: "Start work, then follow its task.",
      },
    ],
  });

const taskGet = async (handler: McpHandler, taskId: string) =>
  (await Effect.runPromise(
    handler.handle({
      jsonrpc: "2.0",
      id: 1,
      method: "tasks/get",
      params: { taskId, _meta: META },
    }),
  )) as JsonObject;

test("a work id that is a verb of the first monitor's collection is the task of the monitor that issued it", async () => {
  const jobs = workCollection(
    "jobs",
    (id) => Effect.succeed(answer({ id }, { work: { id, state: "working", ...WORK } })),
    [
      defineOperation(
        {
          operation: "jobs.recent",
          summary: "List the recent jobs",
          effect: "read",
          on: "collection",
          input: z.object({}),
          outputs: [report("Recent", z.object({ ids: z.array(z.string()) }))],
          examples: [{}],
        },
        () => Effect.succeed({ ids: [] }),
      ),
    ],
  );
  const builds = workCollection("builds", (id) =>
    Effect.succeed(answer({ id }, { work: { id, state: "working", ...WORK } })),
  );
  const answered = await taskGet(mcpHandler(tool(jobs, builds)), "recent");
  expect(answered["result"]).toMatchObject({
    resultType: "complete",
    taskId: "recent",
    status: "working",
  });
});

test("a monitor that could not look makes the task unreachable (-32603), not unknown", async () => {
  const jobs = workCollection("jobs", () =>
    QueueUnavailable.fail({ message: "the queue does not answer" }),
  );
  const answered = await taskGet(mcpHandler(tool(jobs)), "w1");
  expect(answered["error"]).toMatchObject({ code: -32603 });
});

test("a task is its caller's: another caller's tasks/get of its id is -32602, as for an id nobody issued", async () => {
  // the work w1 is caller a's; the monitor looks among the caller's own work
  const jobs = workCollection("jobs", (id, caller) =>
    caller === "a" && id === "w1"
      ? Effect.succeed(answer({ id }, { work: { id, state: "working", ...WORK } }))
      : WorkNotFound.fail({ message: `no work ${id} of this caller`, field: "/id" }),
  );
  const works = tool(jobs);
  expect((await taskGet(mcpHandler(works, { caller: "a" }), "w1"))["result"]).toMatchObject({
    taskId: "w1",
    status: "working",
  });
  expect((await taskGet(mcpHandler(works, { caller: "b" }), "w1"))["error"]).toMatchObject({
    code: -32602,
  });
});
