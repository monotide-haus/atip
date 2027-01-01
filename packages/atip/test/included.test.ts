/**
 * ATIP-0032@2.0 (D79, contract 2.1): included many-relations `defaultLimit`, target `<target>.list`
 * requirement, derived `Include.<rel>.limit.default`, and `answer(data, { included })` emitting
 * `meta.included` on 2.1 while refusing it on 2.0.
 */
import { describe, expect, test } from "bun:test";
import { Effect } from "effect";
import { z } from "zod";
import {
  answer,
  builtin,
  defineCollection,
  defineOperation,
  defineTool,
  report,
  type Tool,
} from "../src/index.ts";
import { reserved } from "../src/zod.ts";

const run = async (tool: Tool, operation: string, args?: Record<string, unknown>) => {
  const reply = await Effect.runPromise(
    tool.handle("cli", args === undefined ? { operation } : { operation, arguments: args }),
  );
  if (reply.kind !== "envelope") throw new Error("expected envelope");
  return reply.envelope;
};

const User = z.object({ id: z.string(), name: z.string() });
const Member = z.object({
  id: z.string(),
  name: z.string(),
  owners: z.array(User).optional(),
});

const usersCollection = defineCollection({
  collection: "users",
  summary: "Users: list",
  item: "User",
  query: {
    defaultSort: ["name"],
    fields: [{ name: "name", operators: ["$eq"], sortable: true, help: "User name" }],
    limits: { depth: 1, conditions: 4, listItems: 10, maxLimit: 50 },
  },
});

const usersGet = defineOperation(
  {
    operation: "users.get",
    summary: "Get one user",
    effect: "read",
    input: z.object({ id: reserved.id }),
    outputs: [report("User", User)],
    examples: [{ id: "u1" }],
  },
  () => Effect.succeed({ id: "u1", name: "Grace" }),
);

const usersList = defineOperation(
  {
    operation: "users.list",
    summary: "List users",
    effect: "read",
    input: z.object({
      limit: reserved.limit,
      cursor: reserved.cursor,
      where: reserved.where,
      sort: reserved.sort,
    }),
    outputs: [report("UserList", z.object({ items: z.array(User) }))],
    examples: [{}],
  },
  () => Effect.succeed({ items: [] }),
);

const membersCollection = (relation: {
  readonly many?: true;
  readonly maxLimit?: number;
  readonly defaultLimit?: number;
  readonly collection?: string;
}) =>
  defineCollection({
    collection: "members",
    summary: "Members: get, list",
    item: "Member",
    query: {
      fields: [{ name: "name", operators: ["$eq"], sortable: true, help: "Member name" }],
      relations: [
        {
          name: "owners",
          collection: relation.collection ?? "users",
          ...(relation.many !== undefined ? { many: relation.many } : {}),
          ...(relation.maxLimit !== undefined ? { maxLimit: relation.maxLimit } : {}),
          ...(relation.defaultLimit !== undefined ? { defaultLimit: relation.defaultLimit } : {}),
        },
      ],
      limits: { depth: 1, conditions: 4, listItems: 10, maxLimit: 50 },
    },
  });

const makeMemberTool = (opts: {
  readonly defaultLimit?: number;
  readonly includeUsersList?: boolean;
  readonly emitIncluded?: boolean;
  readonly groups?: boolean;
}) => {
  const membersGet = defineOperation(
    {
      operation: "members.get",
      summary: "Get one member",
      effect: "read",
      input: z.object({
        id: reserved.id,
        include: reserved.include,
      }),
      outputs: [report("Member", Member)],
      examples: [{ id: "m1" }],
    },
    () =>
      Effect.succeed(
        opts.emitIncluded
          ? answer(
              { id: "m1", name: "Ada", owners: [{ id: "u1", name: "Grace" }] },
              {
                included: [
                  {
                    path: "/owners",
                    total: 3,
                    next: { operation: "users.list", arguments: {} },
                  },
                ],
              },
            )
          : { id: "m1", name: "Ada" },
      ),
  );
  const membersList = defineOperation(
    {
      operation: "members.list",
      summary: "List members",
      effect: "read",
      input: z.object({
        limit: reserved.limit,
        cursor: reserved.cursor,
        where: reserved.where,
        sort: reserved.sort,
        include: reserved.include,
      }),
      outputs: [report("MemberList", z.object({ items: z.array(Member) }))],
      examples: [{}],
    },
    () => Effect.succeed({ items: [] }),
  );
  const ops =
    opts.includeUsersList === false
      ? [builtin.schema, membersGet, membersList, usersGet]
      : [builtin.schema, membersGet, membersList, usersGet, usersList];
  return defineTool({
    name: "acme",
    version: "1.0.0",
    level: "L1",
    surface: "v1",
    collections: [
      membersCollection({
        many: true,
        maxLimit: 20,
        ...(opts.defaultLimit !== undefined ? { defaultLimit: opts.defaultLimit } : {}),
      }),
      usersCollection,
    ],
    ...(opts.groups
      ? {
          groups: [{ group: "directory", summary: "Directory", collections: ["members", "users"] }],
        }
      : {}),
    operations: ops,
  });
};

describe("ATIP-0032@2.0 included many-relations (D79, contract 2.1)", () => {
  test("defineCollection rejects invalid defaultLimit values", () => {
    expect(() => membersCollection({ defaultLimit: 5 })).toThrow(
      /defaultLimit is declared only on a relation with many/,
    );
    expect(() => membersCollection({ many: true, maxLimit: 10, defaultLimit: 11 })).toThrow(
      /defaultLimit \(11\) exceeds maxLimit \(10\)/,
    );
    expect(() => membersCollection({ many: true, maxLimit: 10, defaultLimit: 0 })).toThrow(
      /defaultLimit is a positive integer/,
    );
    expect(() => membersCollection({ many: true, maxLimit: 10, defaultLimit: 2.5 })).toThrow(
      /defaultLimit is a positive integer/,
    );
  });

  test("declaring defaultLimit promotes contractVersion to 2.1 and emits default on Include.<rel>.limit", async () => {
    const tool = makeMemberTool({ defaultLimit: 5 });
    expect(tool.catalog("cli").contractVersion).toBe("2.1");

    const schemasEnv = await run(tool, "schema", { operation: "members.get", schemas: true });
    expect(schemasEnv["ok"]).toBe(true);
    if (schemasEnv["ok"] !== true) return;
    const includeSchema = (
      schemasEnv["data"] as {
        schemas: {
          Include: { properties: { owners: { properties: { limit: Record<string, unknown> } } } };
        };
      }
    ).schemas.Include;
    expect(includeSchema.properties.owners.properties.limit).toEqual({
      type: "integer",
      minimum: 1,
      maximum: 20,
      default: 5,
    });
  });

  test("omitting defaultLimit keeps a 2.0 tool at 2.0 and omits default on Include.<rel>.limit", async () => {
    const tool = makeMemberTool({});
    expect(tool.catalog("cli").contractVersion).toBe("2.0");

    const schemasEnv = await run(tool, "schema", { operation: "members.get", schemas: true });
    expect(schemasEnv["ok"]).toBe(true);
    if (schemasEnv["ok"] !== true) return;
    const includeSchema = (
      schemasEnv["data"] as {
        schemas: {
          Include: { properties: { owners: { properties: { limit: Record<string, unknown> } } } };
        };
      }
    ).schemas.Include;
    expect(includeSchema.properties.owners.properties.limit).toEqual({
      type: "integer",
      minimum: 1,
      maximum: 20,
    });
  });

  test("on 2.1, a many: true relation targeting a collection without <target>.list is rejected", () => {
    expect(() => makeMemberTool({ defaultLimit: 5, includeUsersList: false })).toThrow(
      /targets users, which offers no users\.list/,
    );
  });

  test("answer(data, { included }) emits meta.included on 2.1", async () => {
    const tool = makeMemberTool({ defaultLimit: 1, emitIncluded: true });
    const env = await run(tool, "members.get", { id: "m1", include: { owners: {} } });
    expect(env["ok"]).toBe(true);
    if (env["ok"] !== true) return;
    const meta = env["meta"] as Record<string, unknown>;
    expect(meta["contractVersion"]).toBe("2.1");
    expect(meta["included"]).toEqual([
      {
        path: "/owners",
        total: 3,
        next: { operation: "users.list", arguments: {} },
      },
    ]);
  });

  test("answer(data, { included }) is refused with INTERNAL on a 2.0 tool", async () => {
    const tool = makeMemberTool({ emitIncluded: true });
    expect(tool.catalog("cli").contractVersion).toBe("2.0");
    const env = await run(tool, "members.get", { id: "m1", include: { owners: { limit: 1 } } });
    expect(env["ok"]).toBe(false);
    if (env["ok"] !== false) return;
    const error = env["error"] as Record<string, unknown>;
    expect(error["code"]).toBe("INTERNAL");
    expect(String(error["message"])).toContain("meta.included");
  });
});
