/**
 * The reference tool `acme` of examples/README.md with zod inputs and the JSON Schema outputs of `acme-schemas.ts`.
 * Everything else (the world, collections, errors, handlers, tool options) is `acme-common.ts`, shared with the Effect
 * Schema acme of `acme-effect.ts`; everything a binding or the core adds (meta, steps, hints, projection, codes,
 * statuses) comes from the package.
 */
import { z } from "zod";
import {
  defineOperation,
  type IdempotencyStore,
  type JsonSchema,
  report,
  stream,
  type Tool,
} from "../src/index.ts";
import { jsonArgument, pathArgument, reserved, sharedArgument } from "../src/zod.ts";
import {
  type AcmeWorld,
  acmeOperations,
  acmeTool,
  DAY,
  FIELDS,
  KEBAB_NAME,
  newWorld,
  ONE_LINE,
  reservedTags,
  SORT_HELP,
} from "./acme-common.ts";
import { acmeSchemas } from "./acme-schemas.ts";

export { type AcmeWorld, newWorld } from "./acme-common.ts";

const team = sharedArgument(
  "team",
  z.string().meta({ description: "The team", cli: { short: "t" } }),
);
const limit = (maximum?: number) =>
  (maximum === undefined ? z.int().min(1) : z.int().min(1).max(maximum))
    .default(50)
    .meta({ description: "Return at most this many items", cli: { valueName: "N" } });
const sort = z
  .array(z.string())
  .optional()
  .meta({ description: SORT_HELP, cli: { commaList: true } });

/** The output schemas of an operation, and one of them by name. */
const S = (id: string): Record<string, JsonSchema> => acmeSchemas[id] ?? {};
const out = (id: string, name: string): JsonSchema => S(id)[name] ?? {};

/** acme's operations with zod inputs, before `acmeTool` places them in the tool. */
export const operations = (world: AcmeWorld) => {
  const O = acmeOperations(world);
  return [
    defineOperation(
      {
        ...O.build.spec,
        input: z.object({
          quiet: z.boolean().optional().describe("Print no step events, only the result"),
          verbose: z
            .int()
            .min(0)
            .max(2)
            .default(0)
            .meta({
              description:
                "Print more detail per step: 1 adds timings, 2 adds commands (at most 2)",
              cli: { short: "v", count: true },
            }),
        }),
        outputs: [
          stream(
            "BuildResult",
            out("build", "BuildResult"),
            "BuildEvent",
            out("build", "BuildEvent"),
          ),
        ],
      },
      O.build.handler,
    ),
    defineOperation(
      {
        ...O["comments.create"].spec,
        input: z.object({
          parent: reserved.parent,
          body: z.string().describe("The comment text, one paragraph"),
          idempotencyKey: reserved.idempotencyKey,
        }),
        outputs: [report("Comment", out("comments.create", "Comment"))],
      },
      O["comments.create"].handler,
    ),
    defineOperation(
      {
        ...O["comments.list"].spec,
        input: z.object({
          parent: reserved.parent,
          limit: limit(),
          cursor: reserved.cursor,
          all: reserved.all,
        }),
        outputs: [report("CommentList", out("comments.list", "CommentList"))],
        schemas: S("comments.list"),
      },
      O["comments.list"].handler,
    ),
    defineOperation(
      {
        ...O["deploys.create"].spec,
        input: z.object({
          environment: z
            .string()
            .regex(KEBAB_NAME)
            .meta({
              description: "The environment to deploy to (staging, production)",
              cli: { position: 0 },
            }),
          idempotencyKey: reserved.idempotencyKey,
        }),
        outputs: [report("DeployAccepted", out("deploys.create", "DeployAccepted"))],
      },
      O["deploys.create"].handler,
    ),
    defineOperation(
      {
        ...O["deploys.get"].spec,
        input: z.object({
          id: reserved.id,
          wait: reserved.wait,
          timeout: z
            .string()
            .default("10m")
            .meta({
              description: "How long wait holds the request (90s, 10m, 1h30m)",
              cli: { valueName: "DURATION" },
            }),
        }),
        outputs: [report("DeployStatus", out("deploys.get", "DeployStatus"))],
      },
      O["deploys.get"].handler,
    ),
    defineOperation(
      {
        ...O["deploys.history"].spec,
        input: z.object({
          group: z.string().meta({
            description:
              "The deployment group: a named set of environments, unrelated to member groups",
            cli: { valueName: "DEPLOY_GROUP" },
          }),
        }),
        outputs: [report("DeployHistoryReport", out("deploys.history", "DeployHistoryReport"))],
      },
      O["deploys.history"].handler,
    ),
    defineOperation(
      {
        ...O["filters.test"].spec,
        input: z.object({
          filter: jsonArgument({ type: ["object", "boolean"] }).meta({
            description: "The filter: an object of field conditions, or true/false",
            cli: { position: 0, valueName: "FILTER_JSON" },
          }),
          scope: jsonArgument({
            properties: { $ref: { type: "string" } },
            description: 'A member reference may be given as {"$ref": "<member>"}.',
          })
            .optional()
            .meta({
              description:
                'Restrict the count to members matching this JSON value; {"$ref": "<member>"} names one member',
              cli: { valueName: "JSON" },
            }),
          weight: z
            .number()
            .min(-1e20)
            .max(1e20)
            .optional()
            .describe("Weigh each match by this factor; any number up to 1e20 in magnitude"),
        }),
        outputs: [report("FilterTestReport", out("filters.test", "FilterTestReport"))],
      },
      O["filters.test"].handler,
    ),
    defineOperation(
      {
        ...O.lint.spec,
        input: z.object({
          file: z
            .array(pathArgument())
            .default(["acme.yaml"])
            .meta({
              description: "The files to check (default: acme.yaml)",
              cli: { position: 0, variadic: true },
            }),
        }),
        outputs: [report("LintReport", out("lint", "LintReport"))],
      },
      O.lint.handler,
    ),
    defineOperation(
      {
        ...O["members.create"].spec,
        input: z.object({
          team,
          name: z.string().max(100).describe("The member's display name"),
          idempotencyKey: reserved.idempotencyKey,
          dryRun: reserved.dryRun,
        }),
        outputs: [report("Member", out("members.create", "Member"))],
        schemas: S("members.create"),
      },
      O["members.create"].handler,
    ),
    defineOperation(
      {
        ...O["members.delete"].spec,
        input: z.object({
          id: reserved.id,
          commit: reserved.commit,
          planDigest: reserved.planDigest,
          idempotencyKey: reserved.idempotencyKey,
        }),
        outputs: [report("DeleteReport", out("members.delete", "DeleteReport"))],
      },
      O["members.delete"].handler,
    ),
    defineOperation(
      {
        ...O["members.export"].spec,
        input: z.object({ team }),
        outputs: [
          report("ExportResult", out("members.export", "ExportResult"), {
            fields: FIELDS["members.export"],
          }),
        ],
        schemas: S("members.export"),
      },
      O["members.export"].handler,
    ),
    defineOperation(
      {
        ...O["members.find"].spec,
        input: z.object({
          team,
          name: z
            .string()
            .max(100)
            .regex(ONE_LINE)
            .describe("The display name: one line, without leading or trailing white space"),
        }),
        outputs: [report("MemberFindReport", out("members.find", "MemberFindReport"))],
      },
      O["members.find"].handler,
    ),
    defineOperation(
      {
        ...O["members.get"].spec,
        input: z.object({ id: reserved.id, include: reserved.include }),
        outputs: [
          report("Member", out("members.get", "Member"), { fields: FIELDS["members.get"] }),
        ],
        schemas: S("members.get"),
      },
      O["members.get"].handler,
    ),
    defineOperation(
      {
        ...O["members.list"].spec,
        input: z.object({
          team,
          limit: limit(100),
          cursor: reserved.cursor,
          all: reserved.all,
          where: reserved.where,
          sort,
          include: reserved.include,
        }),
        outputs: [
          report("MemberList", out("members.list", "MemberList"), {
            fields: FIELDS["members.list"],
          }),
        ],
        schemas: S("members.list"),
      },
      O["members.list"].handler,
    ),
    defineOperation(
      {
        ...O["members.prune"].spec,
        input: z.object({
          team,
          before: z
            .string()
            .regex(DAY)
            .meta({
              description: "Delete records dated before this day (YYYY-MM-DD)",
              cli: { valueName: "DATE" },
            }),
          commit: reserved.commit,
          planDigest: reserved.planDigest,
        }),
        outputs: [report("PruneReport", out("members.prune", "PruneReport"))],
      },
      O["members.prune"].handler,
    ),
    defineOperation(
      {
        ...O["members.roster"].spec,
        input: z.object({ team }),
        outputs: [
          report("RosterReport", out("members.roster", "RosterReport"), {
            fields: FIELDS["members.roster"],
          }),
        ],
        schemas: S("members.roster"),
      },
      O["members.roster"].handler,
    ),
    defineOperation(
      {
        ...O["members.select"].spec,
        input: z.object({
          team,
          tag: z.array(z.string().regex(KEBAB_NAME)).meta({
            description: "A tag the member carries; repeat it or give a comma-separated list",
            cli: { commaList: true },
          }),
          role: z
            .array(z.enum(["owner", "maintainer", "member"]))
            .optional()
            .meta({
              description:
                "A role the member holds, any of them; repeat it or give a comma-separated list",
              cli: { commaList: true },
            }),
          group: z
            .string()
            .optional()
            .meta({
              description:
                "Only the members of this member group (a set of members within the team)",
              cli: { valueName: "MEMBER_GROUP" },
            }),
        }),
        outputs: [report("MemberSelectReport", out("members.select", "MemberSelectReport"))],
      },
      O["members.select"].handler,
    ),
    defineOperation(
      {
        ...O["members.tag"].spec,
        input: z.object({
          id: reserved.id,
          tag: z.string().regex(KEBAB_NAME).describe("The tag to add"),
          by: z
            .string()
            .max(254)
            .meta({
              format: "email",
              description: "Who adds the tag, an email address (recorded, not checked)",
              cli: { valueName: "EMAIL" },
            })
            .optional(),
        }),
        validators: [reservedTags],
        outputs: [report("MemberTagReport", out("members.tag", "MemberTagReport"))],
        batch: {
          name: "BatchMemberTagReport",
          schema: out("members.tag", "BatchMemberTagReport"),
          when: "the CLI input is an array",
          maxItems: 100,
        },
      },
      O["members.tag"].handler,
    ),
    defineOperation(
      {
        ...O["members.update"].spec,
        input: z.object({
          id: reserved.id,
          name: z.string().max(100).describe("The member's new display name"),
          idempotencyKey: reserved.idempotencyKey,
        }),
        outputs: [report("Member", out("members.update", "Member"))],
        schemas: S("members.update"),
      },
      O["members.update"].handler,
    ),
    defineOperation(
      {
        ...O["pages.label"].spec,
        input: z.object({
          id: reserved.id,
          label: z
            .array(z.string())
            .describe(
              "A label, lowercase group:value (topic:setup, status:draft); repeat it for several labels",
            ),
          reason: z
            .string()
            .optional()
            .meta({
              description: "Why, one sentence (kept in the history)",
              cli: { valueName: "TEXT" },
            }),
          dryRun: reserved.dryRun,
        }),
        outputs: [report("PageLabels", out("pages.label", "PageLabels"))],
      },
      O["pages.label"].handler,
    ),
    defineOperation(
      {
        ...O["pages.recent"].spec,
        input: z.object({}),
        outputs: [report("RecentPages", out("pages.recent", "RecentPages"))],
      },
      O["pages.recent"].handler,
    ),
    defineOperation(
      {
        ...O["quota.get"].spec,
        input: z.object({}),
        outputs: [report("Quota", out("quota.get", "Quota"))],
      },
      O["quota.get"].handler,
    ),
    defineOperation(
      {
        ...O["users.list"].spec,
        input: z.object({
          limit: limit(50),
          cursor: reserved.cursor,
          all: reserved.all,
          where: reserved.where,
          sort: reserved.sort,
        }),
        outputs: [
          report("UserList", out("users.list", "UserList"), { fields: FIELDS["users.list"] }),
        ],
        schemas: S("users.list"),
      },
      O["users.list"].handler,
    ),
  ];
};

/** `acme` with zod inputs, a fresh world and idempotency store, as each recorded session of examples starts. */
export const acme = (world: AcmeWorld = newWorld(), idempotency?: IdempotencyStore): Tool =>
  acmeTool(operations(world), idempotency);
