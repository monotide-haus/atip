// The output schemas of the reference tool `acme` as examples/core/schema-schemas-acme.*.json declares them (every
// schema of each operation but the derived `Input` and query layers): the JSON Schemas test/acme.ts gives its outputs.
import type { JsonSchema } from "../src/index.ts";

export const acmeSchemas: Record<string, Record<string, JsonSchema>> = {
  build: {
    BuildResult: {
      type: "object",
      required: ["artifacts"],
      properties: {
        artifacts: {
          type: "integer",
          minimum: 0,
        },
      },
      additionalProperties: false,
    },
    BuildEvent: {
      type: "object",
      required: ["step", "status"],
      properties: {
        step: {
          type: "string",
        },
        status: {
          enum: ["started", "done"],
        },
      },
      additionalProperties: false,
    },
  },
  "comments.create": {
    Comment: {
      type: "object",
      required: ["id", "body"],
      properties: {
        id: {
          type: "string",
        },
        body: {
          type: "string",
        },
      },
      additionalProperties: false,
    },
  },
  "comments.list": {
    CommentList: {
      type: "object",
      required: ["items"],
      properties: {
        items: {
          type: "array",
          items: {
            $ref: "#/schemas/Comment",
          },
        },
      },
      additionalProperties: false,
    },
    Comment: {
      type: "object",
      required: ["id", "body"],
      properties: {
        id: {
          type: "string",
        },
        body: {
          type: "string",
        },
      },
      additionalProperties: false,
    },
  },
  "deploys.create": {
    DeployAccepted: {
      type: "object",
      required: ["id", "environment", "state"],
      additionalProperties: false,
      properties: {
        id: {
          type: "string",
          description: "The identifier to follow with deploys.get",
        },
        environment: {
          type: "string",
        },
        state: {
          const: "accepted",
          description: "Accepted, not done",
        },
      },
    },
  },
  "deploys.get": {
    DeployStatus: {
      type: "object",
      required: ["id", "environment", "state"],
      additionalProperties: false,
      properties: {
        id: {
          type: "string",
        },
        environment: {
          type: "string",
        },
        state: {
          enum: ["accepted", "running", "done", "failed", "cancelled"],
        },
      },
    },
  },
  "deploys.history": {
    DeployHistoryReport: {
      type: "object",
      required: ["deployments"],
      properties: {
        deployments: {
          type: "array",
          items: {
            type: "object",
            required: ["id", "environment", "state"],
            properties: {
              id: {
                type: "string",
              },
              environment: {
                type: "string",
              },
              state: {
                enum: ["succeeded", "failed", "running"],
              },
            },
            additionalProperties: false,
          },
        },
      },
      additionalProperties: false,
    },
  },
  "filters.test": {
    FilterTestReport: {
      type: "object",
      required: ["matched"],
      properties: {
        matched: {
          type: "integer",
          minimum: 0,
        },
      },
      additionalProperties: false,
    },
  },
  lint: {
    LintReport: {
      type: "object",
      required: ["files", "clean"],
      properties: {
        files: {
          type: "array",
          items: {
            type: "object",
            required: ["path", "problems"],
            properties: {
              path: {
                type: "string",
              },
              problems: {
                type: "integer",
                minimum: 0,
              },
            },
            additionalProperties: false,
          },
        },
        clean: {
          type: "boolean",
        },
      },
      additionalProperties: false,
    },
  },
  "members.create": {
    Member: {
      type: "object",
      description: "One member.",
      required: ["id", "name", "profile", "tags"],
      properties: {
        id: {
          type: "string",
        },
        name: {
          type: "string",
        },
        profile: {
          anyOf: [
            {
              $ref: "#/schemas/Profile",
            },
            {
              type: "null",
            },
          ],
        },
        tags: {
          type: "array",
          items: {
            type: "string",
          },
        },
        joinedAt: {
          type: "string",
          format: "date",
          description: "The day the member joined.",
        },
        active: {
          type: "boolean",
        },
        owners: {
          description: "The relation `owners`: present when the request's include names it.",
          type: "array",
          items: {
            $ref: "#/schemas/User",
          },
        },
        badge: {
          description:
            "A structural enum on a member kept whole: allowed, since it is not a cut node (ATIP-0030 5).",
          enum: [
            {
              kind: "gold",
            },
            {
              kind: "silver",
              since: 2024,
            },
          ],
        },
        note: {
          description:
            "Free-form note; never a whole Profile. Not a cut node, so projection leaves its schema, and the shared Profile it names, unchanged.",
          not: {
            $ref: "#/schemas/Profile",
          },
        },
        "display-name": {
          type: "string",
          description:
            'The name shown in the directory; its key is not an identifier, so its field path is ["display-name"].',
        },
        attributes: {
          description:
            "Free-form directory attributes: a map, so each key is selectable (ATIP-0030 3).",
          type: "object",
          additionalProperties: {
            type: ["string", "number", "boolean"],
          },
        },
        labels: {
          description:
            "Label sets, one map per source: an array of maps, so keys are selected through labels[] (ATIP-0030 3).",
          type: "array",
          items: {
            type: "object",
            additionalProperties: {
              type: "string",
            },
          },
        },
        settings: {
          description:
            "A map written with an empty properties member, as some schema generators emit it.",
          type: "object",
          properties: {},
          additionalProperties: true,
        },
      },
      additionalProperties: false,
    },
    Profile: {
      type: "object",
      required: ["name", "email", "timezone"],
      properties: {
        name: {
          type: "string",
        },
        email: {
          type: "string",
        },
        timezone: {
          enum: ["UTC", "Asia/Seoul", "Europe/Berlin"],
        },
      },
      additionalProperties: false,
    },
    User: {
      type: "object",
      description: "One user, an owner of members.",
      required: ["id", "name", "email"],
      properties: {
        id: {
          type: "string",
        },
        name: {
          type: "string",
        },
        email: {
          type: "string",
        },
      },
      additionalProperties: false,
    },
  },
  "members.delete": {
    DeleteReport: {
      type: "object",
      required: ["id", "committed", "effects"],
      additionalProperties: false,
      properties: {
        id: {
          type: "string",
        },
        committed: {
          type: "boolean",
        },
        planDigest: {
          type: "string",
          description: "Present on a preview: the digest to commit with",
        },
        effects: {
          type: "array",
          items: {
            type: "object",
            required: ["action", "target", "detail"],
            additionalProperties: false,
            properties: {
              action: {
                enum: ["delete", "append"],
              },
              target: {
                type: "string",
              },
              detail: {
                type: "string",
              },
            },
          },
        },
        deleted: {
          type: "boolean",
          description: "Present after a commit",
        },
      },
    },
  },
  "members.export": {
    ExportReport: {
      type: "object",
      required: ["items"],
      properties: {
        items: {
          $ref: "#/schemas/ExportPage",
        },
      },
      additionalProperties: false,
    },
    ExportPage: {
      type: "object",
      required: ["items", "total"],
      properties: {
        items: {
          type: "array",
          items: {
            $ref: "#/schemas/ExportRow",
          },
        },
        total: {
          type: "integer",
          minimum: 0,
        },
      },
      additionalProperties: false,
    },
    ExportRow: {
      type: "object",
      required: ["id", "name", "email"],
      properties: {
        id: {
          type: "string",
        },
        name: {
          type: "string",
        },
        email: {
          type: "string",
        },
      },
      additionalProperties: false,
    },
    ExportResult: {
      description: "null when the team has not been exported yet.",
      anyOf: [
        {
          $ref: "#/schemas/ExportReport",
        },
        {
          type: "null",
        },
      ],
    },
  },
  "members.find": {
    MemberFindReport: {
      type: "object",
      required: ["members"],
      properties: {
        members: {
          type: "array",
          items: {
            type: "object",
            required: ["id", "name"],
            properties: {
              id: {
                type: "string",
              },
              name: {
                type: "string",
              },
            },
            additionalProperties: false,
          },
        },
      },
      additionalProperties: false,
    },
  },
  "members.get": {
    Member: {
      type: "object",
      description: "One member.",
      required: ["id", "name", "profile", "tags"],
      properties: {
        id: {
          type: "string",
        },
        name: {
          type: "string",
        },
        profile: {
          anyOf: [
            {
              $ref: "#/schemas/Profile",
            },
            {
              type: "null",
            },
          ],
        },
        tags: {
          type: "array",
          items: {
            type: "string",
          },
        },
        joinedAt: {
          type: "string",
          format: "date",
          description: "The day the member joined.",
        },
        active: {
          type: "boolean",
        },
        owners: {
          description: "The relation `owners`: present when the request's include names it.",
          type: "array",
          items: {
            $ref: "#/schemas/User",
          },
        },
        badge: {
          description:
            "A structural enum on a member kept whole: allowed, since it is not a cut node (ATIP-0030 5).",
          enum: [
            {
              kind: "gold",
            },
            {
              kind: "silver",
              since: 2024,
            },
          ],
        },
        note: {
          description:
            "Free-form note; never a whole Profile. Not a cut node, so projection leaves its schema, and the shared Profile it names, unchanged.",
          not: {
            $ref: "#/schemas/Profile",
          },
        },
        "display-name": {
          type: "string",
          description:
            'The name shown in the directory; its key is not an identifier, so its field path is ["display-name"].',
        },
        attributes: {
          description:
            "Free-form directory attributes: a map, so each key is selectable (ATIP-0030 3).",
          type: "object",
          additionalProperties: {
            type: ["string", "number", "boolean"],
          },
        },
        labels: {
          description:
            "Label sets, one map per source: an array of maps, so keys are selected through labels[] (ATIP-0030 3).",
          type: "array",
          items: {
            type: "object",
            additionalProperties: {
              type: "string",
            },
          },
        },
        settings: {
          description:
            "A map written with an empty properties member, as some schema generators emit it.",
          type: "object",
          properties: {},
          additionalProperties: true,
        },
      },
      additionalProperties: false,
    },
    Profile: {
      type: "object",
      required: ["name", "email", "timezone"],
      properties: {
        name: {
          type: "string",
        },
        email: {
          type: "string",
        },
        timezone: {
          enum: ["UTC", "Asia/Seoul", "Europe/Berlin"],
        },
      },
      additionalProperties: false,
    },
    User: {
      type: "object",
      description: "One user, an owner of members.",
      required: ["id", "name", "email"],
      properties: {
        id: {
          type: "string",
        },
        name: {
          type: "string",
        },
        email: {
          type: "string",
        },
      },
      additionalProperties: false,
    },
  },
  "members.list": {
    MemberList: {
      type: "object",
      required: ["items"],
      properties: {
        items: {
          type: "array",
          items: {
            $ref: "#/schemas/Member",
          },
        },
      },
      additionalProperties: false,
    },
    Member: {
      type: "object",
      description: "One member.",
      required: ["id", "name", "profile", "tags"],
      properties: {
        id: {
          type: "string",
        },
        name: {
          type: "string",
        },
        profile: {
          anyOf: [
            {
              $ref: "#/schemas/Profile",
            },
            {
              type: "null",
            },
          ],
        },
        tags: {
          type: "array",
          items: {
            type: "string",
          },
        },
        joinedAt: {
          type: "string",
          format: "date",
          description: "The day the member joined.",
        },
        active: {
          type: "boolean",
        },
        owners: {
          description: "The relation `owners`: present when the request's include names it.",
          type: "array",
          items: {
            $ref: "#/schemas/User",
          },
        },
        badge: {
          description:
            "A structural enum on a member kept whole: allowed, since it is not a cut node (ATIP-0030 5).",
          enum: [
            {
              kind: "gold",
            },
            {
              kind: "silver",
              since: 2024,
            },
          ],
        },
        note: {
          description:
            "Free-form note; never a whole Profile. Not a cut node, so projection leaves its schema, and the shared Profile it names, unchanged.",
          not: {
            $ref: "#/schemas/Profile",
          },
        },
        "display-name": {
          type: "string",
          description:
            'The name shown in the directory; its key is not an identifier, so its field path is ["display-name"].',
        },
        attributes: {
          description:
            "Free-form directory attributes: a map, so each key is selectable (ATIP-0030 3).",
          type: "object",
          additionalProperties: {
            type: ["string", "number", "boolean"],
          },
        },
        labels: {
          description:
            "Label sets, one map per source: an array of maps, so keys are selected through labels[] (ATIP-0030 3).",
          type: "array",
          items: {
            type: "object",
            additionalProperties: {
              type: "string",
            },
          },
        },
        settings: {
          description:
            "A map written with an empty properties member, as some schema generators emit it.",
          type: "object",
          properties: {},
          additionalProperties: true,
        },
      },
      additionalProperties: false,
    },
    Profile: {
      type: "object",
      required: ["name", "email", "timezone"],
      properties: {
        name: {
          type: "string",
        },
        email: {
          type: "string",
        },
        timezone: {
          enum: ["UTC", "Asia/Seoul", "Europe/Berlin"],
        },
      },
      additionalProperties: false,
    },
    User: {
      type: "object",
      description: "One user, an owner of members.",
      required: ["id", "name", "email"],
      properties: {
        id: {
          type: "string",
        },
        name: {
          type: "string",
        },
        email: {
          type: "string",
        },
      },
      additionalProperties: false,
    },
  },
  "members.prune": {
    PruneReport: {
      type: "object",
      required: ["team", "before", "committed", "effects"],
      additionalProperties: false,
      properties: {
        team: {
          type: "string",
        },
        before: {
          type: "string",
        },
        committed: {
          type: "boolean",
        },
        planDigest: {
          type: "string",
          description: "Present on a preview: the digest to commit with",
        },
        effects: {
          type: "array",
          items: {
            type: "object",
            required: ["action", "target", "detail"],
            additionalProperties: false,
            properties: {
              action: {
                enum: ["delete", "append"],
              },
              target: {
                type: "string",
              },
              detail: {
                type: "string",
              },
            },
          },
        },
        deleted: {
          type: "integer",
          minimum: 0,
          description: "Present after a commit",
        },
      },
    },
  },
  "members.roster": {
    RosterReport: {
      type: "object",
      required: ["member/list"],
      properties: {
        "member/list": {
          type: "array",
          items: {
            $ref: "#/schemas/RosterRow",
          },
        },
      },
      additionalProperties: false,
    },
    RosterRow: {
      type: "object",
      required: ["id", "name", "email"],
      properties: {
        id: {
          type: "string",
        },
        name: {
          type: "string",
        },
        email: {
          type: "string",
        },
      },
      additionalProperties: false,
    },
  },
  "members.select": {
    MemberSelectReport: {
      type: "object",
      required: ["members"],
      properties: {
        members: {
          type: "array",
          items: {
            type: "object",
            required: ["id", "name", "tags", "role"],
            properties: {
              id: {
                type: "string",
              },
              name: {
                type: "string",
              },
              tags: {
                type: "array",
                items: {
                  type: "string",
                },
              },
              role: {
                enum: ["owner", "maintainer", "member"],
              },
            },
            additionalProperties: false,
          },
        },
      },
      additionalProperties: false,
    },
  },
  "members.tag": {
    MemberTagReport: {
      type: "object",
      required: ["id", "tags", "unchanged"],
      properties: {
        id: {
          type: "string",
        },
        tags: {
          type: "array",
          items: {
            type: "string",
          },
        },
        unchanged: {
          type: "boolean",
        },
      },
      additionalProperties: false,
    },
    BatchMemberTagReport: {
      type: "object",
      description: "Deliberately permissive: the batch report schema applies whatever this says.",
    },
  },
  "members.update": {
    Member: {
      type: "object",
      description: "One member.",
      required: ["id", "name", "profile", "tags"],
      properties: {
        id: {
          type: "string",
        },
        name: {
          type: "string",
        },
        profile: {
          anyOf: [
            {
              $ref: "#/schemas/Profile",
            },
            {
              type: "null",
            },
          ],
        },
        tags: {
          type: "array",
          items: {
            type: "string",
          },
        },
        joinedAt: {
          type: "string",
          format: "date",
          description: "The day the member joined.",
        },
        active: {
          type: "boolean",
        },
        owners: {
          description: "The relation `owners`: present when the request's include names it.",
          type: "array",
          items: {
            $ref: "#/schemas/User",
          },
        },
        badge: {
          description:
            "A structural enum on a member kept whole: allowed, since it is not a cut node (ATIP-0030 5).",
          enum: [
            {
              kind: "gold",
            },
            {
              kind: "silver",
              since: 2024,
            },
          ],
        },
        note: {
          description:
            "Free-form note; never a whole Profile. Not a cut node, so projection leaves its schema, and the shared Profile it names, unchanged.",
          not: {
            $ref: "#/schemas/Profile",
          },
        },
        "display-name": {
          type: "string",
          description:
            'The name shown in the directory; its key is not an identifier, so its field path is ["display-name"].',
        },
        attributes: {
          description:
            "Free-form directory attributes: a map, so each key is selectable (ATIP-0030 3).",
          type: "object",
          additionalProperties: {
            type: ["string", "number", "boolean"],
          },
        },
        labels: {
          description:
            "Label sets, one map per source: an array of maps, so keys are selected through labels[] (ATIP-0030 3).",
          type: "array",
          items: {
            type: "object",
            additionalProperties: {
              type: "string",
            },
          },
        },
        settings: {
          description:
            "A map written with an empty properties member, as some schema generators emit it.",
          type: "object",
          properties: {},
          additionalProperties: true,
        },
      },
      additionalProperties: false,
    },
    Profile: {
      type: "object",
      required: ["name", "email", "timezone"],
      properties: {
        name: {
          type: "string",
        },
        email: {
          type: "string",
        },
        timezone: {
          enum: ["UTC", "Asia/Seoul", "Europe/Berlin"],
        },
      },
      additionalProperties: false,
    },
    User: {
      type: "object",
      description: "One user, an owner of members.",
      required: ["id", "name", "email"],
      properties: {
        id: {
          type: "string",
        },
        name: {
          type: "string",
        },
        email: {
          type: "string",
        },
      },
      additionalProperties: false,
    },
  },
  "pages.label": {
    PageLabels: {
      type: "object",
      required: ["id", "labels", "changed"],
      additionalProperties: false,
      properties: {
        id: {
          type: "string",
        },
        labels: {
          type: "array",
          items: {
            type: "string",
          },
        },
        changed: {
          type: "boolean",
          description: "false when every label was there already and nothing was written",
        },
      },
    },
  },
  "pages.recent": {
    RecentPages: {
      type: "object",
      required: ["pages"],
      properties: {
        pages: {
          type: "array",
          items: {
            type: "string",
          },
        },
      },
      additionalProperties: false,
    },
  },
  "quota.get": {
    Quota: {
      type: "object",
      required: ["limit", "used"],
      properties: {
        limit: {
          type: "integer",
          minimum: 0,
        },
        used: {
          type: "integer",
          minimum: 0,
        },
      },
      additionalProperties: false,
    },
  },
  "users.list": {
    UserList: {
      type: "object",
      required: ["items"],
      properties: {
        items: {
          type: "array",
          items: {
            $ref: "#/schemas/User",
          },
        },
      },
      additionalProperties: false,
    },
    User: {
      type: "object",
      description: "One user, an owner of members.",
      required: ["id", "name", "email"],
      properties: {
        id: {
          type: "string",
        },
        name: {
          type: "string",
        },
        email: {
          type: "string",
        },
      },
      additionalProperties: false,
    },
  },
};
