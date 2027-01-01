/** catalog.schema.json: a successful answer of the `schema` operation. */
import { Schema } from "effect";
import {
  allOf,
  count,
  extensible,
  json,
  matching,
  minProperties,
  not,
  number,
  open,
  positive,
  text,
} from "./checks.ts";
import * as envelope from "./envelope.ts";
import * as error from "./error.ts";
import * as registryEntry from "./registry-entry.ts";
import * as step from "./step.ts";
import * as warningEntry from "./warning-entry.ts";

// ---- the definitions the catalog only renames ----

const operationId = Schema.toType(Schema.suspend(() => step.defs.operationId));
const argumentName = Schema.toType(Schema.suspend(() => step.defs.argumentName));
const inputDocument = Schema.toType(Schema.suspend(() => step.defs.arguments));
const word = Schema.toType(Schema.suspend(() => step.defs.word));
const schemaVersion = Schema.toType(Schema.suspend(() => envelope.defs.schemaVersion));

// ---- words ----

const effect = Schema.toType(Schema.Literals(["read", "write", "destructive"]));
const idempotency = Schema.toType(
  Schema.Literals(["replay-safe", "content-keyed", "appends", "once"]),
);
const binding = Schema.toType(Schema.Literals(["cli", "http", "mcp"]));
const level = Schema.toType(Schema.Literals(["L1", "L2"]));
const summary = Schema.toType(text());
const on = Schema.toType(
  Schema.Literals(["collection", "item"]).annotate({
    description:
      "Where an action of a collection acts: on the collection, or on one item of it (`id`). `list`, `get`, `create`, `update`, `delete` and root operations have no `on`.",
  }),
);
const surface = Schema.toType(
  matching(/^v[1-9][0-9]*$/u).annotate({
    description: "The tool's surface version segment, the first path segment on HTTP.",
  }),
);
const schemaRef = Schema.toType(matching(/^#\/schemas\/[A-Za-z][A-Za-z0-9]*$/u));
const when = Schema.toType(
  text().annotate({
    description:
      "Which request selects this output, in words, over the arguments (`quiet is true`).",
  }),
);
const jsonType = Schema.toType(
  Schema.Literals(["null", "boolean", "object", "array", "number", "string", "integer"]),
);
const scalar = Schema.toType(Schema.Union([Schema.Null, Schema.Boolean, number, Schema.String]));
const possibleValues = Schema.toType(
  Schema.Array(Schema.String).check(Schema.isMinLength(1), Schema.isUnique()),
);

// ---- the domain profile ----

export type DomainNode = {
  readonly minimum?: number;
  readonly maximum?: number;
  readonly exclusiveMinimum?: number;
  readonly exclusiveMaximum?: number;
  readonly multipleOf?: number;
  readonly minLength?: number;
  readonly maxLength?: number;
  readonly pattern?: string;
  readonly type?: (typeof jsonType)["Type"] | ReadonlyArray<(typeof jsonType)["Type"]>;
  readonly enum?: ReadonlyArray<(typeof scalar)["Type"]>;
  readonly const?: (typeof scalar)["Type"];
  readonly properties?: { readonly [name: string]: DomainNode };
  readonly required?: ReadonlyArray<string>;
  readonly additionalProperties?: boolean | DomainNode;
  readonly items?: DomainNode;
  readonly minItems?: number;
  readonly maxItems?: number;
  readonly title?: string;
  readonly description?: string;
  readonly $comment?: string;
  readonly format?: string;
};

const nested = Schema.suspend((): Schema.Codec<DomainNode> => domainNode);
const size = Schema.optionalKey(count());

const domainNode: Schema.Codec<DomainNode> = Schema.toType(
  Schema.Struct({
    minimum: Schema.optionalKey(number),
    maximum: Schema.optionalKey(number),
    exclusiveMinimum: Schema.optionalKey(number),
    exclusiveMaximum: Schema.optionalKey(number),
    multipleOf: Schema.optionalKey(number.check(Schema.isGreaterThan(0))),
    minLength: size,
    maxLength: size,
    pattern: Schema.optionalKey(matching(/^\^.*\$$/u)).annotateKey({
      description:
        "`^`, an I-Regexp (RFC 9485) body with the restrictions of ATIP-0020 3, and `$`.",
    }),
    type: Schema.optionalKey(
      Schema.Union([
        jsonType,
        Schema.Array(jsonType).check(Schema.isMinLength(1), Schema.isUnique()),
      ]),
    ),
    enum: Schema.optionalKey(Schema.Array(scalar).check(Schema.isMinLength(1), Schema.isUnique())),
    const: Schema.optionalKey(scalar),
    properties: Schema.optionalKey(Schema.Record(Schema.String, nested)),
    required: Schema.optionalKey(Schema.Array(Schema.String).check(Schema.isUnique())),
    additionalProperties: Schema.optionalKey(Schema.Union([Schema.Boolean, nested])),
    items: Schema.optionalKey(nested),
    minItems: size,
    maxItems: size,
    title: Schema.optionalKey(Schema.String),
    description: Schema.optionalKey(Schema.String),
    $comment: Schema.optionalKey(Schema.String),
    format: Schema.optionalKey(Schema.String).annotateKey({
      description: "An annotation only: it asserts nothing (ATIP-0020 2).",
    }),
  }),
);

const domain = Schema.toType(
  Schema.Union([domainNode])
    .annotate({
      description:
        "The interoperable domain profile (ATIP-0020 2 and 3, ATIP-0019 2): which keywords fit which valueType, safe-integer bounds and the I-Regexp form of `pattern` are checked by scripts/check.ts.",
    })
    .check(minProperties(1)),
);

// ---- arguments ----

const cli = Schema.toType(
  extensible({
    position: size.annotateKey({
      description: "The place among the operands, from 0; makes the argument an operand.",
    }),
    variadic: Schema.optionalKey(Schema.Boolean).annotateKey({
      description: "The operand takes the rest of the words (an array).",
      default: false,
    }),
    short: Schema.optionalKey(matching(/^[a-zA-Z]$/u)),
    valueName: Schema.optionalKey(matching(/^[A-Z0-9_|:=@.-]*[A-Z][A-Z0-9_|:=@.-]*$/u)).annotateKey(
      {
        description:
          "The placeholder shown in help: upper case, with the separators of composite placeholders. Default: the argument name in upper snake case.",
      },
    ),
    env: Schema.optionalKey(matching(/^[A-Z][A-Z0-9_]*$/u)),
    commaList: Schema.optionalKey(Schema.Boolean).annotateKey({
      description: "One argv value of this repeatable argument is a comma-separated list.",
      default: false,
    }),
    count: Schema.optionalKey(Schema.Boolean).annotateKey({
      description: "An integer argument given by repeating its flag (`-vv`).",
      default: false,
    }),
  })
    .annotate({
      description:
        "An argument's command-line facts, which the other bindings ignore and the catalogs they serve leave out.",
    })
    .check(minProperties(1)),
);

const argumentShape = extensible({
  name: argumentName,
  valueType: Schema.optionalKey(
    Schema.Literals(["boolean", "integer", "number", "string", "path", "enum", "json"]),
  ).annotateKey({ default: "string" }),
  possibleValues: Schema.optionalKey(possibleValues),
  required: Schema.optionalKey(Schema.Boolean).annotateKey({ default: false }),
  repeatable: Schema.optionalKey(Schema.Boolean).annotateKey({ default: false }),
  default: Schema.optionalKey(json).annotateKey({
    description:
      "The typed value used when the argument is absent; absent when there is none, or when it is computed (see defaultNote).",
    default: null,
  }),
  defaultNote: Schema.optionalKey(text()),
  domain: Schema.optionalKey(domain),
  help: text(),
  cli: Schema.optionalKey(cli),
}).annotate({
  description:
    "One argument. `name` is the camelCase key of the input document. The value types are closed branches: `enum` has `possibleValues` and no other type has them; `boolean` is never required or repeatable and its default is false (absent).",
});

const noPossibleValues = not(
  open({ possibleValues: Schema.Unknown }),
  "only an enum has possibleValues",
);

const plainArgument = open({
  valueType: Schema.optionalKey(Schema.Literals(["integer", "number", "string", "path", "json"])),
})
  .annotate({ description: "A string, path, integer, number or json argument." })
  .check(noPossibleValues);

const enumArgument = open({
  valueType: Schema.Literal("enum"),
  possibleValues: Schema.Unknown,
}).annotate({ description: "An enum argument." });

const booleanArgument = open({
  valueType: Schema.Literal("boolean"),
  required: Schema.optionalKey(Schema.Literal(false)),
  repeatable: Schema.optionalKey(Schema.Literal(false)),
})
  .annotate({ description: "A boolean argument." })
  .check(noPossibleValues);

/** An argument's shape, narrowed by its value type. */
type Argument = (typeof argumentShape)["Type"] &
  (
    | { readonly valueType?: "integer" | "number" | "string" | "path" | "json" }
    | { readonly valueType: "enum"; readonly possibleValues: unknown }
    | { readonly valueType: "boolean"; readonly required?: false; readonly repeatable?: false }
  );

const isArgument = (value: (typeof argumentShape)["Type"]): value is Argument => {
  if (value.valueType === "enum") return value.possibleValues !== undefined;
  if (value.valueType === "boolean")
    return (
      (value.required === undefined || value.required === false) &&
      (value.repeatable === undefined || value.repeatable === false)
    );
  return true;
};

const argument = Schema.toType(
  argumentShape
    .check(allOf(Schema.Union([plainArgument, enumArgument, booleanArgument], { mode: "oneOf" })))
    .pipe(
      Schema.refine(isArgument, {
        expected: "an argument matching one of its valueType branches",
        toJsonSchema: () => ({}),
      }),
    ),
);

// ---- outputs and input ----

const fields = Schema.toType(
  Schema.Struct({
    records: matching(/^(\/([^~/]|~[01])*)*$/u).annotateKey({
      description:
        'RFC 6901 JSON pointer of the record array in data, or "" when data is the record.',
    }),
    paths: Schema.Array(envelope.defs.fieldPath).check(Schema.isMinLength(1), Schema.isUnique()),
    keep: Schema.optionalKey(Schema.Array(envelope.defs.fieldPath).check(Schema.isUnique())),
    default: Schema.optionalKey(
      Schema.Array(envelope.defs.fieldPath).check(Schema.isMinLength(1), Schema.isUnique()),
    ),
  }).annotate({ description: "Field selection (ATIP-0029, ATIP-0030)." }),
);

const outputSchemaVersion = Schema.optionalKey(schemaVersion).annotateKey({ default: "1.0" });

const outputReport = Schema.toType(
  extensible({
    kind: Schema.optionalKey(Schema.Literal("report")),
    schemaRef: schemaRef.annotateKey({
      description: "The JSON Schema of `data`; `#/schemas/X` resolves in the schemas answer.",
    }),
    schemaVersion: outputSchemaVersion,
    batch: Schema.optionalKey(Schema.Boolean).annotateKey({
      description: "A batch's output (CLI binding only).",
    }),
    when: Schema.optionalKey(when),
    fields: Schema.optionalKey(fields),
  }),
);

const outputStream = Schema.toType(
  extensible({
    kind: Schema.Literal("stream"),
    schemaRef: schemaRef.annotateKey({
      description: "The JSON Schema of the end line's result `data`.",
    }),
    eventRef: schemaRef.annotateKey({ description: "The JSON Schema of an event line's `data`." }),
    schemaVersion: outputSchemaVersion,
    when: Schema.optionalKey(when),
  }),
);

const outputArtifact = Schema.toType(
  extensible({
    kind: Schema.Literal("artifact"),
    schemaRef,
    mediaType: matching(/^[a-z]+\/[a-zA-Z0-9.+-]+$/u).annotateKey({
      description: "The bytes the CLI prints in text mode; an envelope with `--json`.",
    }),
    schemaVersion: outputSchemaVersion,
    when: Schema.optionalKey(when),
  }),
);

const output = Schema.toType(
  Schema.Union([outputReport, outputStream, outputArtifact], { mode: "oneOf" }).annotate({
    description:
      "One form an operation answers. A `report` (the default) has no `mediaType` and no `eventRef`; a `stream` has `eventRef`; an `artifact` (CLI text mode only) has `mediaType`.",
  }),
);

const input = Schema.toType(
  Schema.Struct({
    batch: Schema.optionalKey(Schema.Boolean).annotateKey({ default: false }),
    maxBytes: positive,
    maxItems: Schema.optionalKey(positive),
  }).annotate({
    description:
      "`maxBytes` bounds every request body and every `--input`. A batch (CLI only) declares `batch: true` and `maxItems`.",
  }),
);

// ---- constraints and validators ----

const constraintCondition = Schema.toType(
  Schema.Struct({
    name: argumentName,
    in: Schema.optionalKey(
      Schema.Array(Schema.Union([Schema.String, number])).check(
        Schema.isMinLength(1),
        Schema.isUnique(),
      ),
    ),
  }).annotate({
    description: "When the argument `name` is given (with a value in `in`, when present).",
  }),
);

const argumentNames = Schema.Array(argumentName).check(Schema.isMinLength(1), Schema.isUnique());

const constraintNames = Schema.toType(
  extensible({
    rule: Schema.Literals(["atLeastOne", "exactlyOne", "atMostOne"]),
    names: Schema.Array(argumentName).check(Schema.isMinLength(2), Schema.isUnique()),
    code: Schema.optionalKey(error.defs.code),
    help: Schema.optionalKey(text()),
  }),
);

const constraintRequires = Schema.toType(
  extensible({
    rule: Schema.Literal("requires"),
    if: constraintCondition,
    require: argumentNames,
    code: Schema.optionalKey(error.defs.code),
    help: Schema.optionalKey(text()),
  }),
);

const constraintForbids = Schema.toType(
  extensible({
    rule: Schema.Literal("forbids"),
    if: constraintCondition,
    forbid: argumentNames,
    code: Schema.optionalKey(error.defs.code),
    help: Schema.optionalKey(text()),
  }),
);

const constraint = Schema.toType(
  Schema.Union([constraintNames, constraintRequires, constraintForbids], {
    mode: "oneOf",
  }).annotate({
    description:
      "A stateless relation between arguments. `atLeastOne`, `exactlyOne` and `atMostOne` take `names`; `requires` takes `if` and `require`; `forbids` takes `if` and `forbid`.",
  }),
);

const validator = Schema.toType(
  extensible({
    arguments: argumentNames,
    code: error.defs.code,
    description: text(),
  }).annotate({
    description: "A stateless check outside the domain profile and the constraint vocabulary.",
  }),
);

// ---- the query profile ----

const operator = Schema.toType(
  Schema.Literals([
    "$eq",
    "$ne",
    "$lt",
    "$lte",
    "$gt",
    "$gte",
    "$in",
    "$nin",
    "$exists",
    "$contains",
    "$startsWith",
  ]),
);

const queryFieldShape = extensible({
  name: envelope.defs.fieldPath.annotateKey({
    description: "A field path (ATIP-0029 1) into the collection's item.",
  }),
  valueType: Schema.optionalKey(
    Schema.Literals(["boolean", "integer", "number", "string", "enum"]),
  ).annotateKey({ default: "string" }),
  possibleValues: Schema.optionalKey(possibleValues),
  domain: Schema.optionalKey(domain),
  repeatable: Schema.optionalKey(Schema.Boolean).annotateKey({ default: false }),
  operators: Schema.Array(operator).check(Schema.isMinLength(1), Schema.isUnique()).annotateKey({
    description:
      "The comparison operators the field takes: a non-empty subset of the row of ATIP-0031 2 for its type.",
  }),
  sortable: Schema.optionalKey(Schema.Boolean).annotateKey({ default: false }),
  help: text(),
}).annotate({
  description:
    "One queryable field. `path` and `json` values are never queryable; `enum` has `possibleValues` and no other type has them.",
});

const plainField = open({
  valueType: Schema.optionalKey(Schema.Literals(["boolean", "integer", "number", "string"])),
}).check(noPossibleValues);

const enumField = open({
  valueType: Schema.Literal("enum"),
  possibleValues: Schema.Unknown,
});

/** A queryable field's shape, narrowed by its value type. */
type QueryField = (typeof queryFieldShape)["Type"] &
  (
    | { readonly valueType?: "boolean" | "integer" | "number" | "string" }
    | { readonly valueType: "enum"; readonly possibleValues: unknown }
  );

const isQueryField = (value: (typeof queryFieldShape)["Type"]): value is QueryField =>
  value.valueType === "enum" ? value.possibleValues !== undefined : true;

const queryField = Schema.toType(
  queryFieldShape.check(allOf(Schema.Union([plainField, enumField], { mode: "oneOf" }))).pipe(
    Schema.refine(isQueryField, {
      expected: "a queryable field matching one of its valueType branches",
      toJsonSchema: () => ({}),
    }),
  ),
);

const queryRelation = Schema.toType(
  extensible({
    name: matching(/^[A-Za-z_][A-Za-z0-9_]*$/u),
    collection: word,
    many: Schema.optionalKey(Schema.Boolean).annotateKey({ default: false }),
    maxLimit: Schema.optionalKey(positive).annotateKey({
      description:
        "Bounds `include.<relation>.limit`; required with `many: true` and absent otherwise (a pairing scripts/check.ts judges).",
    }),
    defaultLimit: Schema.optionalKey(positive).annotateKey({
      description:
        "Default limit applied when `include.<relation>.limit` is omitted; allowed only with `many: true` and at most `maxLimit`. Contract 2.1.",
    }),
    fields: Schema.optionalKey(
      Schema.Array(envelope.defs.fieldPath).check(Schema.isMinLength(1), Schema.isUnique()),
    ).annotateKey({
      description:
        "Paths into the target item that narrow the selectable paths and are the default selection.",
    }),
  }).annotate({
    description:
      "A relation `include` embeds: `name` is the member of the item that holds the related item (or, with `many`, items) of `collection`.",
  }),
);

const queryLimits = Schema.toType(
  extensible({
    depth: positive,
    conditions: positive,
    listItems: positive,
    maxLimit: positive,
  }).annotate({
    description:
      "The bounds of a query, all positive: the logical depth and the comparison conditions of `where`, the length of each list in it, and the page size.",
  }),
);

const query = Schema.toType(
  extensible({
    defaultSort: Schema.optionalKey(
      Schema.Array(text()).check(Schema.isMinLength(1), Schema.isUnique()),
    ).annotateKey({
      description:
        "The sort used when the request gives none: field paths with an optional leading `-`, each sortable or `id`.",
    }),
    fields: Schema.Array(queryField).check(Schema.isMinLength(1)),
    relations: Schema.optionalKey(Schema.Array(queryRelation).check(Schema.isMinLength(1))),
    limits: queryLimits,
  }).annotate({
    description:
      "The query profile of a collection (ATIP-0031, ATIP-0032): its queryable fields, includable relations and the limits of a query.",
  }),
);

// ---- the eight documents ----

const treeEntry = Schema.toType(
  extensible({
    operation: operationId,
    summary,
    effect,
    on: Schema.optionalKey(on),
  }).annotate({
    description:
      "One operation of the tree or of a collection document: its id, summary and effect, and `on` for an action of a collection, `search` among them.",
  }),
);

const collectionSummary = Schema.toType(
  extensible({
    collection: word,
    summary,
    parent: Schema.optionalKey(word).annotateKey({
      description: "The parent collection; one level of nesting.",
    }),
    singleton: Schema.optionalKey(Schema.Boolean).annotateKey({
      description:
        "The one instance of its kind in the tool, or in each item of its parent. Default false, omitted.",
    }),
    singular: Schema.optionalKey(word).annotateKey({
      description:
        "The singular of a plural name that does not end in `s` (`person` of `people`). Never on a singleton. Contract 2.1.",
    }),
    item: Schema.optionalKey(schemaRef).annotateKey({
      description:
        "The item's JSON Schema in the `schemas` answers of the collection's operations.",
    }),
    query: Schema.optionalKey(query),
  }).annotate({
    description: "One collection of the tree: the members the collection document repeats.",
  }),
);

const treeGroup = Schema.toType(
  extensible({
    group: word,
    summary,
    collections: Schema.Array(word).check(Schema.isMinLength(1), Schema.isUnique()),
  }).annotate({
    description: "A group of collections of the tree, by their names. Contract 2.1.",
  }),
);

const treeVerb = Schema.toType(
  extensible({
    verb: word,
    like: word,
    meaning: text(),
    why: text(),
  }).annotate({
    description:
      "A verb of the tool's own: `like` is the listed verb whose handling is nearest, `meaning` what the word does and `why` what a listed verb would lose. Contract 2.1.",
  }),
);

const tree = Schema.toType(
  extensible({
    kind: Schema.Literal("tree"),
    binding,
    level,
    surface,
    arguments: Schema.optionalKey(Schema.Array(argument).check(Schema.isMinLength(1))).annotateKey({
      description:
        "The arguments operations share, defined once; an operation names them by string. Absent when none.",
    }),
    collections: Schema.optionalKey(
      Schema.Array(collectionSummary).check(Schema.isMinLength(1)),
    ).annotateKey({
      description:
        "Every collection once, a parent before its children, in a stable order. Required when an operation belongs to a collection.",
    }),
    groups: Schema.optionalKey(Schema.Array(treeGroup).check(Schema.isMinLength(1))).annotateKey({
      description:
        "Groups of collections, in a stable order: a group name once, a collection of `collections` in at most one group. Contract 2.1.",
    }),
    verbs: Schema.optionalKey(Schema.Array(treeVerb).check(Schema.isMinLength(1))).annotateKey({
      description:
        "The verbs of the tool's own, in a stable order, each once and the verb of an operation of a collection. Contract 2.1.",
    }),
    query: Schema.optionalKey(text()).annotateKey({
      description:
        "Present only on a `schema` answer to `search`; `operations` is then ranked best first and may be empty.",
    }),
    operations: Schema.Array(treeEntry).annotateKey({
      description:
        "Every operation once, in a stable order, `schema` included (and `skills.list` and `skills.get` at L2). Without `query` at least one. On MCP without arguments those of collections may be left out, all of them or none (ATIP-0022 3.1).",
    }),
  }),
);

const collection = Schema.toType(
  extensible({
    kind: Schema.Literal("collection"),
    collection: word,
    summary,
    parent: Schema.optionalKey(word),
    singleton: Schema.optionalKey(Schema.Boolean),
    singular: Schema.optionalKey(word),
    item: Schema.optionalKey(schemaRef),
    query: Schema.optionalKey(query),
    guides: Schema.optionalKey(
      Schema.Array(word).check(Schema.isMinLength(1), Schema.isUnique()),
    ).annotateKey({
      description:
        "Ids of guides `skills.list` lists that apply to the collection; not in its summary in the tree. Contract 2.1.",
    }),
    operations: Schema.Array(treeEntry).check(Schema.isMinLength(1)),
  }).annotate({
    description: "One stored collection: its members, its `query` registry and its operations.",
  }),
);

const schemaMap = Schema.toType(
  Schema.Record(Schema.String, Schema.Union([Schema.Record(Schema.String, json), Schema.Boolean]))
    .annotate({
      description:
        "JSON Schemas keyed by name; `#/schemas/X` resolves against this object. `Input` is the derived input schema.",
    })
    .check(Schema.isPropertyNames(matching(/^[A-Za-z][A-Za-z0-9]*$/u)), minProperties(1)),
);

const operation = Schema.toType(
  extensible({
    kind: Schema.Literal("operation"),
    operation: operationId,
    summary,
    effect,
    on: Schema.optionalKey(on),
    idempotency: Schema.optionalKey(idempotency),
    effectNote: Schema.optionalKey(text()).annotateKey({
      description:
        "Effects of a successful run the effect class does not say. Never permits a refusal or preview to write; the note of `planMemory` is the one thing a preview writes.",
    }),
    planMemory: Schema.optionalKey(
      extensible({
        directory: Schema.optionalKey(text()).annotateKey({
          description: "CLI only, and required there: where the tool keeps what it remembers.",
        }),
      }),
    ).annotateKey({
      description:
        "The operation keeps the digest of the plan it last showed a party, so that the party may commit without `planDigest` (ATIP-0041 1.6). On a `destructive` operation only. Contract 2.1.",
    }),
    async: Schema.optionalKey(extensible({ monitor: operationId })).annotateKey({
      description:
        "The operation starts work it does not finish; its answer is accepted, not done. `monitor` is the tool's own `read` operation that reports or waits for that work.",
    }),
    arguments: Schema.optionalKey(
      Schema.Array(Schema.Union([argument, argumentName], { mode: "oneOf" })).check(
        Schema.isMinLength(1),
      ),
    ).annotateKey({
      description:
        "The operation's own arguments in full, and the names of the shared (tree) and reserved arguments it takes. The reserved arguments its document implies are not listed.",
    }),
    constraints: Schema.optionalKey(Schema.Array(constraint).check(Schema.isMinLength(1))),
    validators: Schema.optionalKey(Schema.Array(validator).check(Schema.isMinLength(1))),
    errors: Schema.optionalKey(
      Schema.Array(error.defs.code).check(Schema.isMinLength(1), Schema.isUnique()),
    ).annotateKey({
      description: "Every error code the operation can emit, except the implied ones.",
    }),
    outputs: Schema.Array(output).check(Schema.isMinLength(1)),
    input,
    examples: Schema.Array(inputDocument).check(Schema.isMinLength(1)).annotateKey({
      description:
        "Complete input documents that satisfy the operation's requirements, without placeholders.",
    }),
  }),
);

const schemas = Schema.toType(
  Schema.Struct({
    kind: Schema.Literal("schemas"),
    operation: operationId,
    schemas: schemaMap,
    rejects: Schema.optionalKey(
      Schema.Array(Schema.Array(inputDocument).check(Schema.isMinLength(1))).check(
        Schema.isMinLength(1),
      ),
    ).annotateKey({
      description:
        "One list per validator of the operation document, in its order: complete input documents that satisfy every declared requirement, constraint and domain and that the validator refuses.",
    }),
  }).annotate({
    description:
      "The JSON Schemas an operation document's refs reach, the derived `Input` schema, and the `rejects` of its validators.",
  }),
);

const errors = Schema.toType(
  Schema.Struct({
    kind: Schema.Literal("errors"),
    errors: Schema.Array(registryEntry.root).check(Schema.isMinLength(1)),
  }),
);

const errorDocument = Schema.toType(
  Schema.Struct({ kind: Schema.Literal("error"), error: registryEntry.root }),
);

const warnings = Schema.toType(
  Schema.Struct({
    kind: Schema.Literal("warnings"),
    warnings: Schema.Array(warningEntry.root).annotateKey({
      description: "The warning registry; empty when the tool registers no warning code.",
    }),
  }).annotate({ description: "The warning registry." }),
);

const warning = Schema.toType(
  Schema.Struct({ kind: Schema.Literal("warning"), warning: warningEntry.root }).annotate({
    description: "One warning registry entry.",
  }),
);

const data = Schema.toType(
  Schema.Union([tree, collection, operation, schemas, errors, errorDocument, warnings, warning], {
    mode: "oneOf",
  }),
);

/** A success envelope whose `meta.operation` is `schema` and whose `data` is one of the eight documents. */
type Answer = Omit<(typeof envelope.defs.success)["Type"], "data" | "meta"> & {
  readonly data: (typeof data)["Type"];
  readonly meta: (typeof envelope.defs.meta)["Type"] & { readonly operation: "schema" };
};

const isSuccessEnvelope = Schema.is(envelope.defs.success);
const isCatalogData = Schema.is(data);

const isAnswer = (value: unknown): value is Answer =>
  isSuccessEnvelope(value) && value.meta.operation === "schema" && isCatalogData(value.data);

export const root = Schema.toType(
  Schema.Unknown.annotate({
    title: "atip/2 catalog (the `schema` operation's answers)",
    description:
      "A successful answer of the `schema` operation (core: self-description). `data.kind` selects one of eight documents: `tree`, `collection`, `operation`, `schemas`, `errors`, `error`, `warnings` and `warning`. The catalog a binding serves describes exactly the operations reachable through that binding; the `cli` members of arguments and the `input.batch`, `input.maxItems`, `artifact` and `batch` members appear only in a CLI catalog. A member at its default is absent. The conditional rules are closed branches here (an output's kind, a constraint's rule, an argument's value type); the rest of the self-description rules (ATIP-0022 7) are checked by scripts/check.ts. Level-neutral: rules that apply only at L2 are checked by the L2 checker. Closed for tools of the current minor; callers read it open.",
  })
    .check(
      allOf(
        envelope.defs.success,
        open({
          meta: Schema.optionalKey(open({ operation: Schema.Literal("schema") })),
          data: Schema.optionalKey(data),
        }),
      ),
    )
    .pipe(
      Schema.refine(isAnswer, {
        expected: "a catalog schema answer",
        toJsonSchema: () => ({}),
      }),
    ),
);

export const defs = {
  data,
  operationId,
  argumentName,
  inputDocument,
  effect,
  idempotency,
  binding,
  level,
  summary,
  on,
  word,
  surface,
  treeEntry,
  collectionSummary,
  treeGroup,
  treeVerb,
  tree,
  collection,
  operator,
  query,
  queryField,
  queryRelation,
  queryLimits,
  errors,
  error: errorDocument,
  warnings,
  warning,
  schemas,
  schemaMap,
  operation,
  argument,
  cli,
  possibleValues,
  domain,
  domainNode,
  jsonType,
  scalar,
  constraint,
  constraintCondition,
  constraintNames,
  constraintRequires,
  constraintForbids,
  validator,
  schemaRef,
  schemaVersion,
  when,
  fields,
  output,
  outputReport,
  outputStream,
  outputArtifact,
  input,
};
