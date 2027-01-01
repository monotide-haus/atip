/** envelope.schema.json: the document every operation answers on every binding. */
import { Schema } from "effect";
import type { Json } from "../json.ts";
import { count, extensible, json, matching, not, positive, text } from "./checks.ts";
import * as error from "./error.ts";
import * as step from "./step.ts";

const contract = Schema.toType(Schema.Literal("atip/2"));

const contractVersion = Schema.toType(
  matching(/^2\.(0|[1-9][0-9]*)$/u).annotate({
    description: "The contract minor the tool implements, `2.<minor>`.",
  }),
);

const schemaVersion = Schema.toType(
  matching(/^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$/u).annotate({
    description:
      "<major>.<minor>. Minor: additive. Major: breaking. On a `schema` answer, the contract minor.",
  }),
);

const tool = Schema.toType(matching(/^[a-z][a-z0-9]*(-[a-z0-9]+)*$/u));

const toolVersion = Schema.toType(text());

const outputName = Schema.toType(
  matching(/^[A-Za-z][A-Za-z0-9]*$/u).annotate({
    description: "The name, in the operation's `schemas`, of the output schema `data` follows.",
  }),
);

const NUL_ESCAPE = "\\u0000";

const fieldPath = Schema.toType(
  matching(
    new RegExp(
      `^([A-Za-z_][A-Za-z0-9_]*|\\["(?:[^"\\\\${NUL_ESCAPE}]|\\\\["\\\\])*"\\])(\\[\\])?((\\.[A-Za-z_][A-Za-z0-9_]*|\\["(?:[^"\\\\${NUL_ESCAPE}]|\\\\["\\\\])*"\\])(\\[\\])?)*$`,
      "u",
    ),
  ).annotate({
    description:
      'A path into a record (ATIP-0029 1): `name`, `.name` and `[]` after a name; a member whose name is not an identifier is a bracketed key `["…"]`, the empty name included and U+0000 excluded; inside the quotes only `\\"` and `\\\\` are escapes. Brackets are valid only for such names, which a script checks.',
  }),
);

const timestamp = Schema.toType(
  Schema.String.annotate({
    description: "An RFC 3339 date-time.",
    format: "date-time",
  }).check(
    Schema.isPattern(
      /^[0-9]{4}-(0[1-9]|1[0-2])-(0[1-9]|[12][0-9]|3[01])T([01][0-9]|2[0-3]):[0-5][0-9]:([0-5][0-9]|60)(\.[0-9]+)?(Z|[+-]([01][0-9]|2[0-3]):[0-5][0-9])$/u,
    ),
  ),
);

const work = Schema.toType(
  extensible({
    id: text(),
    state: Schema.Literals(["working", "done", "failed", "cancelled"]),
    createdAt: timestamp,
    updatedAt: timestamp,
  }).annotate({
    description:
      "Accepted work and every non-refusal answer of its monitor (core: accepted work). `state` is `working`, `done`, `failed` or `cancelled`; a caller treats an unknown value as `working`.",
  }),
);

const warning = Schema.toType(
  Schema.Struct({
    code: error.defs.code,
    message: text(),
    field: Schema.optionalKey(error.defs.field),
  }),
);

const page = Schema.toType(
  Schema.Struct({
    returned: count(),
    nextCursor: Schema.optionalKey(text()),
    total: Schema.optionalKey(count()),
  }).annotate({
    description:
      "Paging. nextCursor is present exactly when more items follow; on 2.0 `meta.next` holds the same step with `cursor`, and on 2.1 `nextCursor` carries it alone.",
  }),
);

const truncated = Schema.toType(
  Schema.Struct({
    path: matching(/^(\/([^~/]|~[01])*)*$/u).annotateKey({
      description: "RFC 6901 JSON pointer into `data` of the list or value cut.",
    }),
    kept: count(),
    total: Schema.optionalKey(count()),
    bytes: Schema.optionalKey(count()),
    maxBytes: Schema.optionalKey(count()),
  }).annotate({ description: "An answer cut by size." }),
);

const included = Schema.toType(
  Schema.Struct({
    path: Schema.String.check(
      Schema.isMinLength(1),
      Schema.isPattern(/^(\/([^~/]|~[01])*)*$/u),
    ).annotateKey({
      description:
        "RFC 6901 JSON pointer into `data` resolving to the cut `many: true` included relation array.",
    }),
    total: Schema.optionalKey(positive).annotateKey({
      description:
        "Exact total count of matching related items for the parent record when known; strictly greater than the embedded array length.",
    }),
    next: step.root.annotateKey({
      description:
        "Runnable step calling `<target>.list` for the parent record's matching related items, without `cursor` or `limit`.",
    }),
  }).annotate({
    description:
      "One cut `many: true` included relation array on a `2.1` answer (ATIP-0032 2.2, 2.3).",
  }),
);

const isNotNull = (value: Json): value is Exclude<Json, null> => value !== null;

/** A value of `meta.context`: any JSON value but null. */
const contextValue = Schema.toType(
  json.check(not(Schema.Null, "a value that is not null")).pipe(
    Schema.refine(isNotNull, {
      expected: "a value that is not null",
      toJsonSchema: () => ({}),
    }),
  ),
);

const meta = Schema.toType(
  extensible({
    operation: Schema.optionalKey(step.defs.operationId),
    contract,
    contractVersion,
    schemaVersion,
    tool,
    toolVersion,
    output: Schema.optionalKey(outputName),
    context: Schema.optionalKey(
      Schema.Record(Schema.String, contextValue)
        .annotate({
          description:
            "Keys: camelCase names of the arguments that select context; values: the values the operation used.",
        })
        .check(Schema.isPropertyNames(matching(/^([a-z][a-zA-Z0-9]*|x-[a-z][a-z0-9-]*)$/u))),
    ),
    next: Schema.optionalKey(Schema.Array(step.root)).annotateKey({
      description: "Steps a caller can run as they stand, best first, on success and on failure.",
    }),
    work: Schema.optionalKey(work),
    warnings: Schema.optionalKey(Schema.Array(warning).check(Schema.isMinLength(1))),
    coverage: Schema.optionalKey(Schema.Record(Schema.String, json)).annotateKey({
      description: "What a check or listing examined.",
    }),
    page: Schema.optionalKey(page),
    fields: Schema.optionalKey(
      Schema.Array(fieldPath).check(Schema.isMinLength(1), Schema.isUnique()),
    ).annotateKey({
      description:
        "The field paths `data` was projected to with `fields`, the always-kept ones included.",
    }),
    truncated: Schema.optionalKey(truncated),
    included: Schema.optionalKey(Schema.Array(included).check(Schema.isMinLength(1))).annotateKey({
      description:
        "Cut `many: true` included relation arrays on a `2.1` answer, in record then `query.relations` order (ATIP-0032 2.2).",
    }),
  }),
);

const success = Schema.toType(
  Schema.Struct({
    ok: Schema.Literal(true),
    data: json.annotateKey({
      description:
        "The output. Its JSON Schema is the schemaRef of the output meta.output names (or of the operation's only output).",
    }),
    meta,
  }),
);

const failure = Schema.toType(
  Schema.Struct({
    ok: Schema.Literal(false),
    error: error.root,
    data: Schema.optionalKey(json).annotateKey({
      description:
        "The partial output of an operation that ran (`error.refused` false): a failed check's findings, a stopped batch's report. Never on a refusal.",
    }),
    meta,
  }),
);

export const root = Schema.toType(
  Schema.Union([success, failure], { mode: "oneOf" }).annotate({
    title: "atip/2 envelope",
    description:
      "The one JSON document every operation answers on every binding (core: the envelope): the stdout line of the CLI, the HTTP response body (a success as it is, a failure inside an RFC 9457 problem object whose extension members are these members), the MCP `structuredContent`. `ok` is true exactly when the outcome is a success (exit 0, status 200, 201 or 202, `isError` false). A failure with `error.refused: true` carries no `data`. Closed for tools of the current minor; callers read it open.",
  }),
);

export const defs = {
  success,
  failure,
  meta,
  contract,
  contractVersion,
  schemaVersion,
  tool,
  toolVersion,
  outputName,
  fieldPath,
  timestamp,
  work,
  warning,
  page,
  truncated,
  included,
};
