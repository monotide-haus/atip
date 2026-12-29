/**
 * The reference tool `acme` of examples/README.md with every input and output in Effect Schema (D51): the same world,
 * collections, errors, handlers and tool options as the zod acme of `acme.ts` (`acme-common.ts`), so every recorded
 * exchange of examples is what this one answers too. The output schemas say what `acme-schemas.ts` says as far as
 * Effect Schema can: where it cannot (a `not`, a structural `enum`, a JSON Schema written another way), the schema
 * below says the nearest thing and the test of the published schemas lists the difference.
 */
import { Effect, Schema } from "effect";
import { defineOperation, type IdempotencyStore, report, stream, type Tool } from "../src/index.ts";
import { jsonArgument, pathArgument, reserved, sharedArgument } from "../src/effect.ts";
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

const team = sharedArgument(
  "team",
  Schema.String.annotate({ description: "The team", cli: { short: "t" } }),
);
/** `limit`: at least 1, at most `maximum` when given, 50 when omitted. */
const limit = (maximum?: number) =>
  (maximum === undefined
    ? Schema.Int.check(Schema.isGreaterThanOrEqualTo(1))
    : Schema.Int.check(Schema.isBetween({ minimum: 1, maximum }))
  )
    .pipe(Schema.withDecodingDefaultKey(Effect.succeed(50)))
    .annotate({ description: "Return at most this many items", cli: { valueName: "N" } });
const sort = Schema.optionalKey(Schema.Array(Schema.String)).annotate({
  description: SORT_HELP,
  cli: { commaList: true },
});

/** A count: an integer of at least 0. */
const Count = Schema.Int.check(Schema.isGreaterThanOrEqualTo(0));

// ---------------------------------------------------------------------------------------------------- outputs

const Profile = Schema.Struct({
  name: Schema.String,
  email: Schema.String,
  timezone: Schema.Literals(["UTC", "Asia/Seoul", "Europe/Berlin"]),
}).annotate({ identifier: "Profile" });

const User = Schema.Struct({
  id: Schema.String,
  name: Schema.String,
  email: Schema.String,
}).annotate({
  identifier: "User",
  description: "One user, an owner of members.",
});

/** A member: every kind of member a projection meets (ATIP-0029 and ATIP-0030), its relation `owners` among them. */
const Member = Schema.Struct({
  id: Schema.String,
  name: Schema.String,
  profile: Schema.NullOr(Profile),
  tags: Schema.Array(Schema.String),
  joinedAt: Schema.optionalKey(
    Schema.String.annotate({ format: "date", description: "The day the member joined." }),
  ),
  active: Schema.optionalKey(Schema.Boolean),
  owners: Schema.optionalKey(
    Schema.Array(User).annotate({
      description: "The relation `owners`: present when the request's include names it.",
    }),
  ),
  badge: Schema.optionalKey(
    Schema.Union([
      Schema.Struct({ kind: Schema.Literal("gold") }),
      Schema.Struct({ kind: Schema.Literal("silver"), since: Schema.Literal(2024) }),
    ]).annotate({
      description:
        "A structural enum on a member kept whole: allowed, since it is not a cut node (ATIP-0030 5).",
    }),
  ),
  note: Schema.optionalKey(
    Schema.Json.annotate({
      description:
        "Free-form note; never a whole Profile. Not a cut node, so projection leaves its schema, and the shared Profile it names, unchanged.",
    }),
  ),
  "display-name": Schema.optionalKey(
    Schema.String.annotate({
      description:
        'The name shown in the directory; its key is not an identifier, so its field path is ["display-name"].',
    }),
  ),
  attributes: Schema.optionalKey(
    Schema.Record(
      Schema.String,
      Schema.Union([Schema.String, Schema.Finite, Schema.Boolean]),
    ).annotate({
      description:
        "Free-form directory attributes: a map, so each key is selectable (ATIP-0030 3).",
    }),
  ),
  labels: Schema.optionalKey(
    Schema.Array(Schema.Record(Schema.String, Schema.String)).annotate({
      description:
        "Label sets, one map per source: an array of maps, so keys are selected through labels[] (ATIP-0030 3).",
    }),
  ),
  settings: Schema.optionalKey(
    Schema.Record(Schema.String, Schema.Json).annotate({
      description:
        "A map written with an empty properties member, as some schema generators emit it.",
    }),
  ),
}).annotate({ identifier: "Member", description: "One member." });

const Comment = Schema.Struct({ id: Schema.String, body: Schema.String }).annotate({
  identifier: "Comment",
});

const ExportRow = Schema.Struct({
  id: Schema.String,
  name: Schema.String,
  email: Schema.String,
}).annotate({ identifier: "ExportRow" });
const ExportPage = Schema.Struct({ items: Schema.Array(ExportRow), total: Count }).annotate({
  identifier: "ExportPage",
});
const ExportReport = Schema.Struct({ items: ExportPage }).annotate({ identifier: "ExportReport" });

const RosterRow = Schema.Struct({
  id: Schema.String,
  name: Schema.String,
  email: Schema.String,
}).annotate({ identifier: "RosterRow" });

const Effects = Schema.Array(
  Schema.Struct({
    action: Schema.Literals(["delete", "append"]),
    target: Schema.String,
    detail: Schema.String,
  }),
);
const PlanDigest = Schema.optionalKey(
  Schema.String.annotate({ description: "Present on a preview: the digest to commit with" }),
);

const Outputs = {
  BuildResult: Schema.Struct({ artifacts: Count }),
  BuildEvent: Schema.Struct({ step: Schema.String, status: Schema.Literals(["started", "done"]) }),
  Comment,
  CommentList: Schema.Struct({ items: Schema.Array(Comment) }),
  DeployAccepted: Schema.Struct({
    id: Schema.String.annotate({ description: "The identifier to follow with deploys.get" }),
    environment: Schema.String,
    state: Schema.Literal("accepted").annotate({ description: "Accepted, not done" }),
  }),
  DeployStatus: Schema.Struct({
    id: Schema.String,
    environment: Schema.String,
    state: Schema.Literals(["accepted", "running", "done", "failed", "cancelled"]),
  }),
  DeployHistoryReport: Schema.Struct({
    deployments: Schema.Array(
      Schema.Struct({
        id: Schema.String,
        environment: Schema.String,
        state: Schema.Literals(["succeeded", "failed", "running"]),
      }),
    ),
  }),
  FilterTestReport: Schema.Struct({ matched: Count }),
  LintReport: Schema.Struct({
    files: Schema.Array(Schema.Struct({ path: Schema.String, problems: Count })),
    clean: Schema.Boolean,
  }),
  DeleteReport: Schema.Struct({
    id: Schema.String,
    committed: Schema.Boolean,
    planDigest: PlanDigest,
    effects: Effects,
    deleted: Schema.optionalKey(Schema.Boolean.annotate({ description: "Present after a commit" })),
  }),
  ExportResult: Schema.NullOr(ExportReport).annotate({
    description: "null when the team has not been exported yet.",
  }),
  MemberFindReport: Schema.Struct({
    members: Schema.Array(Schema.Struct({ id: Schema.String, name: Schema.String })),
  }),
  MemberList: Schema.Struct({ items: Schema.Array(Member) }),
  PruneReport: Schema.Struct({
    team: Schema.String,
    before: Schema.String,
    committed: Schema.Boolean,
    planDigest: PlanDigest,
    effects: Effects,
    deleted: Schema.optionalKey(Count.annotate({ description: "Present after a commit" })),
  }),
  RosterReport: Schema.Struct({ "member/list": Schema.Array(RosterRow) }),
  MemberSelectReport: Schema.Struct({
    members: Schema.Array(
      Schema.Struct({
        id: Schema.String,
        name: Schema.String,
        tags: Schema.Array(Schema.String),
        role: Schema.Literals(["owner", "maintainer", "member"]),
      }),
    ),
  }),
  MemberTagReport: Schema.Struct({
    id: Schema.String,
    tags: Schema.Array(Schema.String),
    unchanged: Schema.Boolean,
  }),
  BatchMemberTagReport: Schema.Record(Schema.String, Schema.Json).annotate({
    description: "Deliberately permissive: the batch report schema applies whatever this says.",
  }),
  PageLabels: Schema.Struct({
    id: Schema.String,
    labels: Schema.Array(Schema.String),
    changed: Schema.Boolean.annotate({
      description: "false when every label was there already and nothing was written",
    }),
  }),
  RecentPages: Schema.Struct({ pages: Schema.Array(Schema.String) }),
  Quota: Schema.Struct({ limit: Count, used: Count }),
  UserList: Schema.Struct({ items: Schema.Array(User) }),
};

// ---------------------------------------------------------------------------------------------------- operations

/** acme's operations with Effect Schema inputs and outputs, before `acmeTool` places them in the tool. */
export const operations = (world: AcmeWorld) => {
  const O = acmeOperations(world);
  return [
    defineOperation(
      {
        ...O.build.spec,
        input: Schema.Struct({
          quiet: Schema.optionalKey(Schema.Boolean).annotate({
            description: "Print no step events, only the result",
          }),
          verbose: Schema.Int.check(Schema.isBetween({ minimum: 0, maximum: 2 }))
            .pipe(Schema.withDecodingDefaultKey(Effect.succeed(0)))
            .annotate({
              description:
                "Print more detail per step: 1 adds timings, 2 adds commands (at most 2)",
              cli: { short: "v", count: true },
            }),
        }),
        outputs: [stream("BuildResult", Outputs.BuildResult, "BuildEvent", Outputs.BuildEvent)],
      },
      O.build.handler,
    ),
    defineOperation(
      {
        ...O["comments.create"].spec,
        input: Schema.Struct({
          parent: reserved.parent,
          body: Schema.String.annotate({ description: "The comment text, one paragraph" }),
          idempotencyKey: reserved.idempotencyKey,
        }),
        outputs: [report("Comment", Outputs.Comment)],
      },
      O["comments.create"].handler,
    ),
    defineOperation(
      {
        ...O["comments.list"].spec,
        input: Schema.Struct({
          parent: reserved.parent,
          limit: limit(),
          cursor: reserved.cursor,
          all: reserved.all,
        }),
        outputs: [report("CommentList", Outputs.CommentList)],
      },
      O["comments.list"].handler,
    ),
    defineOperation(
      {
        ...O["deploys.create"].spec,
        input: Schema.Struct({
          environment: Schema.String.check(Schema.isPattern(KEBAB_NAME)).annotate({
            description: "The environment to deploy to (staging, production)",
            cli: { position: 0 },
          }),
          idempotencyKey: reserved.idempotencyKey,
        }),
        outputs: [report("DeployAccepted", Outputs.DeployAccepted)],
      },
      O["deploys.create"].handler,
    ),
    defineOperation(
      {
        ...O["deploys.get"].spec,
        input: Schema.Struct({
          id: reserved.id,
          wait: reserved.wait,
          timeout: Schema.String.pipe(
            Schema.withDecodingDefaultKey(Effect.succeed("10m")),
          ).annotate({
            description: "How long wait holds the request (90s, 10m, 1h30m)",
            cli: { valueName: "DURATION" },
          }),
        }),
        outputs: [report("DeployStatus", Outputs.DeployStatus)],
      },
      O["deploys.get"].handler,
    ),
    defineOperation(
      {
        ...O["deploys.history"].spec,
        input: Schema.Struct({
          group: Schema.String.annotate({
            description:
              "The deployment group: a named set of environments, unrelated to member groups",
            cli: { valueName: "DEPLOY_GROUP" },
          }),
        }),
        outputs: [report("DeployHistoryReport", Outputs.DeployHistoryReport)],
      },
      O["deploys.history"].handler,
    ),
    defineOperation(
      {
        ...O["filters.test"].spec,
        input: Schema.Struct({
          filter: jsonArgument({ type: ["object", "boolean"] }).annotate({
            description: "The filter: an object of field conditions, or true/false",
            cli: { position: 0, valueName: "FILTER_JSON" },
          }),
          scope: Schema.optionalKey(
            jsonArgument({
              properties: { $ref: { type: "string" } },
              description: 'A member reference may be given as {"$ref": "<member>"}.',
            }),
          ).annotate({
            description:
              'Restrict the count to members matching this JSON value; {"$ref": "<member>"} names one member',
            cli: { valueName: "JSON" },
          }),
          weight: Schema.optionalKey(
            Schema.Finite.check(Schema.isBetween({ minimum: -1e20, maximum: 1e20 })),
          ).annotate({
            description: "Weigh each match by this factor; any number up to 1e20 in magnitude",
          }),
        }),
        outputs: [report("FilterTestReport", Outputs.FilterTestReport)],
      },
      O["filters.test"].handler,
    ),
    defineOperation(
      {
        ...O.lint.spec,
        input: Schema.Struct({
          file: Schema.Array(pathArgument())
            .pipe(Schema.withDecodingDefaultKey(Effect.succeed(["acme.yaml"])))
            .annotate({
              description: "The files to check (default: acme.yaml)",
              cli: { position: 0, variadic: true },
            }),
        }),
        outputs: [report("LintReport", Outputs.LintReport)],
      },
      O.lint.handler,
    ),
    defineOperation(
      {
        ...O["members.create"].spec,
        input: Schema.Struct({
          team,
          name: Schema.String.check(Schema.isMaxLength(100)).annotate({
            description: "The member's display name",
          }),
          idempotencyKey: reserved.idempotencyKey,
          dryRun: reserved.dryRun,
        }),
        outputs: [report("Member", Member)],
      },
      O["members.create"].handler,
    ),
    defineOperation(
      {
        ...O["members.delete"].spec,
        input: Schema.Struct({
          id: reserved.id,
          commit: reserved.commit,
          planDigest: reserved.planDigest,
          idempotencyKey: reserved.idempotencyKey,
        }),
        outputs: [report("DeleteReport", Outputs.DeleteReport)],
      },
      O["members.delete"].handler,
    ),
    defineOperation(
      {
        ...O["members.export"].spec,
        input: Schema.Struct({ team }),
        outputs: [
          report("ExportResult", Outputs.ExportResult, { fields: FIELDS["members.export"] }),
        ],
      },
      O["members.export"].handler,
    ),
    defineOperation(
      {
        ...O["members.find"].spec,
        input: Schema.Struct({
          team,
          name: Schema.String.check(Schema.isMaxLength(100), Schema.isPattern(ONE_LINE)).annotate({
            description: "The display name: one line, without leading or trailing white space",
          }),
        }),
        outputs: [report("MemberFindReport", Outputs.MemberFindReport)],
      },
      O["members.find"].handler,
    ),
    defineOperation(
      {
        ...O["members.get"].spec,
        input: Schema.Struct({ id: reserved.id, include: reserved.include }),
        outputs: [report("Member", Member, { fields: FIELDS["members.get"] })],
      },
      O["members.get"].handler,
    ),
    defineOperation(
      {
        ...O["members.list"].spec,
        input: Schema.Struct({
          team,
          limit: limit(100),
          cursor: reserved.cursor,
          all: reserved.all,
          where: reserved.where,
          sort,
          include: reserved.include,
        }),
        outputs: [report("MemberList", Outputs.MemberList, { fields: FIELDS["members.list"] })],
      },
      O["members.list"].handler,
    ),
    defineOperation(
      {
        ...O["members.prune"].spec,
        input: Schema.Struct({
          team,
          before: Schema.String.check(Schema.isPattern(DAY)).annotate({
            description: "Delete records dated before this day (YYYY-MM-DD)",
            cli: { valueName: "DATE" },
          }),
          commit: reserved.commit,
          planDigest: reserved.planDigest,
        }),
        outputs: [report("PruneReport", Outputs.PruneReport)],
      },
      O["members.prune"].handler,
    ),
    defineOperation(
      {
        ...O["members.roster"].spec,
        input: Schema.Struct({ team }),
        outputs: [
          report("RosterReport", Outputs.RosterReport, { fields: FIELDS["members.roster"] }),
        ],
      },
      O["members.roster"].handler,
    ),
    defineOperation(
      {
        ...O["members.select"].spec,
        input: Schema.Struct({
          team,
          tag: Schema.Array(Schema.String.check(Schema.isPattern(KEBAB_NAME))).annotate({
            description: "A tag the member carries; repeat it or give a comma-separated list",
            cli: { commaList: true },
          }),
          role: Schema.optionalKey(
            Schema.Array(Schema.Literals(["owner", "maintainer", "member"])),
          ).annotate({
            description:
              "A role the member holds, any of them; repeat it or give a comma-separated list",
            cli: { commaList: true },
          }),
          group: Schema.optionalKey(Schema.String).annotate({
            description: "Only the members of this member group (a set of members within the team)",
            cli: { valueName: "MEMBER_GROUP" },
          }),
        }),
        outputs: [report("MemberSelectReport", Outputs.MemberSelectReport)],
      },
      O["members.select"].handler,
    ),
    defineOperation(
      {
        ...O["members.tag"].spec,
        input: Schema.Struct({
          id: reserved.id,
          tag: Schema.String.check(Schema.isPattern(KEBAB_NAME)).annotate({
            description: "The tag to add",
          }),
          by: Schema.optionalKey(Schema.String.check(Schema.isMaxLength(254))).annotate({
            format: "email",
            description: "Who adds the tag, an email address (recorded, not checked)",
            cli: { valueName: "EMAIL" },
          }),
        }),
        validators: [reservedTags],
        outputs: [report("MemberTagReport", Outputs.MemberTagReport)],
        batch: {
          name: "BatchMemberTagReport",
          schema: Outputs.BatchMemberTagReport,
          when: "the CLI input is an array",
          maxItems: 100,
        },
      },
      O["members.tag"].handler,
    ),
    defineOperation(
      {
        ...O["members.update"].spec,
        input: Schema.Struct({
          id: reserved.id,
          name: Schema.String.check(Schema.isMaxLength(100)).annotate({
            description: "The member's new display name",
          }),
          idempotencyKey: reserved.idempotencyKey,
        }),
        outputs: [report("Member", Member)],
      },
      O["members.update"].handler,
    ),
    defineOperation(
      {
        ...O["pages.label"].spec,
        input: Schema.Struct({
          id: reserved.id,
          label: Schema.Array(Schema.String).annotate({
            description:
              "A label, lowercase group:value (topic:setup, status:draft); repeat it for several labels",
          }),
          reason: Schema.optionalKey(Schema.String).annotate({
            description: "Why, one sentence (kept in the history)",
            cli: { valueName: "TEXT" },
          }),
          dryRun: reserved.dryRun,
        }),
        outputs: [report("PageLabels", Outputs.PageLabels)],
      },
      O["pages.label"].handler,
    ),
    defineOperation(
      {
        ...O["pages.recent"].spec,
        input: Schema.Struct({}),
        outputs: [report("RecentPages", Outputs.RecentPages)],
      },
      O["pages.recent"].handler,
    ),
    defineOperation(
      {
        ...O["quota.get"].spec,
        input: Schema.Struct({}),
        outputs: [report("Quota", Outputs.Quota)],
      },
      O["quota.get"].handler,
    ),
    defineOperation(
      {
        ...O["users.list"].spec,
        input: Schema.Struct({
          limit: limit(50),
          cursor: reserved.cursor,
          all: reserved.all,
          where: reserved.where,
          sort: reserved.sort,
        }),
        outputs: [report("UserList", Outputs.UserList, { fields: FIELDS["users.list"] })],
      },
      O["users.list"].handler,
    ),
  ];
};

/** `acme` with Effect Schema inputs and outputs, a fresh world and idempotency store. */
export const acmeEffect = (world: AcmeWorld = newWorld(), idempotency?: IdempotencyStore): Tool =>
  acmeTool(operations(world), idempotency);
