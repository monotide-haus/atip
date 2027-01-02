# @monotide/atip

The [atip/2](https://github.com/journeyWorker/atip) contract (contract version `2.0`) for TypeScript tools built on
Effect 4. You declare each operation once with `defineOperation`, named `[collection "."] verb` (`members.list`,
`build`), its input and outputs in zod 4 or in Effect Schema, and group operations into collections with
`defineCollection`. `defineTool` derives the catalog, the input and output JSON Schemas, the error and warning
registries and the OpenAPI 3.2.1 document from those declarations, and serves them through one transport-free core over
the CLI (`runCli`, `acme members list`), HTTP (`fetchHandler`, `GET /v1/members`) and MCP (`mcpHandler`, three tools
named by effect: `read`, `write`, `destructive`) bindings.

Version 0.25.1 is the current release. Version 0.3.0 cut over from `atip/1` to `atip/2`; no `atip/1` API remains in the
package. Tools on `atip/1` stay on `@monotide/atip` 0.1.

## Install

```sh
bun add @monotide/atip effect      # with Effect Schema
bun add @monotide/atip effect zod  # with zod
```

`effect` (^4.2.3) is a peer dependency: your tool and this package share one copy of Effect, and handlers return an
`Effect` whose error channel is typed to the operation's declared errors and the twelve core codes (`CoreErrors`). `zod`
(^4.6.7) is a dependency of the package, because operations may be declared in it; add it to your tool when you declare
operations in zod. Both libraries take the same path through the package: Standard Schema to decode an input and JSON
Schema (draft 2020-12) to publish the catalog, so a zod tool and an Effect tool that say the same thing publish the same
catalog. The package ships ESM JavaScript with `.d.ts` files and runs on Node 22.19.0 or later and on Bun. The HTTP
surface needs a runtime whose HTTP server reports the `QUERY` method (RFC 10008); Node reports it from 22.2.0 on.

## A tool in one file

Define the collections with `defineCollection` and the operations with `defineOperation`, assemble the tool with
`defineTool`, and hand the tool to `runCli`, `fetchHandler` or `mcpHandler`.

```ts
import { Effect, Stream } from "effect";
import { z } from "zod";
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
import { reserved } from "@monotide/atip/zod";

// <SUBJECT>_<CONDITION>: NOT_FOUND fixes refused: true, retryable: false (ATIP-0002 2)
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
    input: z.object({ id: reserved.id }),
    outputs: [report("Member", z.object({ id: z.string(), name: z.string() }))],
    errors: [MemberNotFound],
    examples: [{ id: "7" }],
  },
  ({ input }) =>
    input.id === "7"
      ? Effect.succeed({ id: "7", name: "Ada" })
      : MemberNotFound.fail({ message: `no member has id ${input.id}`, field: "/id" }),
);

export const acme = defineTool({
  name: "acme",
  version: "1.0.0",
  level: "L1",
  surface: "v1",
  collections: [members],
  operations: [membersGet],
});

// Serve it on one binding per entry point.

// cli.ts: `acme members get 7 --json` (exit status 0, 1 or 2)
process.exitCode = await Effect.runPromise(runCli(acme, process.argv.slice(2)));

// http.ts: GET /v1/members/7, GET /v1/schema, GET /v1/openapi.json, GET /.well-known/api-catalog
export const fetch = toWebHandler(fetchHandler(acme));

// mcp.ts, over stdio: newline-delimited JSON-RPC on stdin and stdout
await Effect.runPromise(
  mcpHandler(acme, { stdio: true }).serveStdio(
    Stream.fromAsyncIterable(process.stdin, (cause) => cause),
    (line) => Effect.sync(() => void process.stdout.write(line)),
  ),
);
```

Everything the package runs for a request is one Effect, and so is every hook and store you give it. A program that already
runs on Effect runs that Effect inside its own (see [Services, spans and callers that leave](#services-spans-and-callers-that-leave));
the three lines above are for one that does not.

The same operation in Effect Schema: the input is a `Schema.Struct`, metadata goes in `.annotate`, and the output's data
is its encoded form, what goes on the wire.

```ts
import { Effect, Schema } from "effect";
import { defineOperation, report } from "@monotide/atip";
import { reserved } from "@monotide/atip/effect";

const membersGet = defineOperation(
  {
    operation: "members.get",
    summary: "Show one member",
    effect: "read",
    input: Schema.Struct({ id: reserved.id }),
    outputs: [report("Member", Schema.Struct({ id: Schema.String, name: Schema.String }))],
    errors: [MemberNotFound],
    examples: [{ id: "7" }],
  },
  ({ input }) =>
    input.id === "7"
      ? Effect.succeed({ id: "7", name: "Ada" })
      : MemberNotFound.fail({ message: `no member has id ${input.id}`, field: "/id" }),
);
```

`packages/atip/smoke.mjs` runs both versions of this tool across all three bindings on Node and on Bun.

## Collections, operation ids and the surface

An operation id is a verb (`build`, `lint`) or a collection and a verb joined by `.` (`members.list`), each a
kebab-case word, at most 64 characters (`ATIP-0018 1.1`). The standard verbs `list`, `get`, `create`, `update` and
`delete` keep their meaning (`list` and `create` act on the collection, `get`, `update` and `delete` on one item, by
the reserved argument `id`); any other verb of a collection is a custom action and declares `on: "collection"` or
`on: "item"` when the verb alone does not say which. The CLI joins the words (`acme members list`), HTTP derives a route
from them (`GET /v1/members`, `POST /v1/members/prune`, `POST /v1/members/{id}/tag`), and MCP takes the id as
`operation`.

Two declarations that break the contract are refused when they are made, by an error that names the operation and the
rule:

- **A `create` whose answer can lack `id`.** A `create` answers the created item, and HTTP answers `201` with its `id` in
  `Location` (`ATIP-0018 1.5`), so `defineTool` requires an object with a required top-level string `id`, stated by
  `properties.id` or, for a record, by `additionalProperties`. It reads the
  published JSON Schema of each report and artifact output and of a stream's end result, through `$ref`, `allOf` and
  every branch of a `oneOf` or `anyOf`. With `dryRun`, one such output is enough: declare the item and the dry-run report
  as two outputs, each with a `when`, and name the output in the handler's answer. A report output that declares `fields`
  with `records: ""` lists `id` in `keep` (so not in `paths` or `default`), and a dry-run report without `id` declares no
  `fields`. A `create` with `async` and a root operation named `create` are not held to this.
- **`IDEMPOTENCY_KEY_CONFLICT` without `idempotencyKey`.** `defineOperation` refuses the code in `errors`, in a
  validator's `error` and in a constraint's `code` of an operation that does not take the key (`ATIP-0022 5.2`).

`defineCollection({ collection, summary, parent?, singleton?, item?, query?, guides? })` declares a collection (`ATIP-0022 4.1`): a
plural noun, its summary, the parent of a nested collection (whose operations take `parent`, as in
`/v1/pages/{parent}/comments`), `singleton: true` for one resource (`quota.get` is `GET /v1/quota`), the name of its
item schema, and its query registry (ATIP-0031 and ATIP-0032): the fields `where` and `sort` may name with their operators, the
relations `include` may name, and the `limits` of a query. An operation of a collection with a registry takes
`reserved.where`, `reserved.sort` and `reserved.include`; the core checks them against the registry before the
handler runs. `guides` names the ids of the tool's guides that apply to the collection; its collection document carries
them, the tree does not.

`defineTool({ surface, collections, operations })` keeps the declared order everywhere: `tree.collections` and
`tree.operations` list them as given, and a child collection is refused before its parent. The package's own entries
are placed with `builtin.schema`, `builtin.skillsList` and `builtin.skillsGet` among the operations and `builtin.skills`
among the collections; any you leave out is appended last. `surface` (`v1`) is the tool's surface version, the first
path segment on HTTP.

`defineTool({ groups })` groups collections for a caller that reads the tree: each `{ group, summary, collections }`, in
the order every tree answer lists them, a collection in at most one group. A binding that does not serve a collection
drops it from its group, and drops a group left empty. A tool with `groups` or with a collection's `guides` declares
contract `2.1`. `schema` with `search` counts the words of the task in the summary of an operation's collection too.

`--help` of an operation marks its required arguments and ends with its first example as one command line; the root help
lists the collections under their groups.

## Declaring arguments

Each member of an operation's `input` (`z.object` or `Schema.Struct`) becomes an argument object in the catalog
(`ATIP-0019 5.1`). Its name must be lower camelCase (`^[a-z][a-z0-9]*([A-Z][a-z0-9]*)*$`), must not end in `Id`
(`ATIP-0018 1.4`), and must not be one of the reserved CLI flag names `json`, `input`, `help` or `version` (`ATIP-0019 4.3`).
Every non-reserved argument requires help text: `.describe("...")` or `.meta({ description: "..." })` in zod,
`.annotate({ description: "..." })` in Effect Schema. The argument helpers come from the subpath of your library,
`@monotide/atip/zod` or `@monotide/atip/effect`, under the same names.

In zod:

```ts
import { z } from "zod";
import { jsonArgument, pathArgument, reserved, sharedArgument } from "@monotide/atip/zod";

const team = sharedArgument(
  "team",
  z.string().meta({ description: "The team", cli: { short: "t" } }),
);

const input = z.object({
  team,
  number: z
    .int()
    .min(1)
    .meta({ description: "The member's number", cli: { position: 0 } }),
  tag: z
    .array(z.string().regex(/^[a-z][a-z0-9-]*$/u))
    .meta({ description: "A tag the member carries", cli: { commaList: true } }),
  role: z
    .array(z.enum(["owner", "maintainer", "member"]))
    .optional()
    .meta({ description: "A role the member holds", cli: { commaList: true } }),
  verbose: z
    .int()
    .min(0)
    .max(2)
    .default(0)
    .meta({ description: "Detail per step (at most 2)", cli: { short: "v", count: true } }),
  file: z
    .array(pathArgument())
    .default(["acme.yaml"])
    .meta({ description: "The files to check", cli: { position: 1, variadic: true } }),
  filter: jsonArgument({ type: ["object", "boolean"] })
    .optional()
    .meta({ description: "A filter object or boolean", cli: { valueName: "FILTER_JSON" } }),
  dryRun: reserved.dryRun,
});
```

The same arguments in Effect Schema:

```ts
import { Effect, Schema } from "effect";
import { jsonArgument, pathArgument, reserved, sharedArgument } from "@monotide/atip/effect";

const team = sharedArgument(
  "team",
  Schema.String.annotate({ description: "The team", cli: { short: "t" } }),
);

const input = Schema.Struct({
  team,
  number: Schema.Int.check(Schema.isGreaterThanOrEqualTo(1)).annotate({
    description: "The member's number",
    cli: { position: 0 },
  }),
  tag: Schema.Array(Schema.String.check(Schema.isPattern(/^[a-z][a-z0-9-]*$/u))).annotate({
    description: "A tag the member carries",
    cli: { commaList: true },
  }),
  role: Schema.optionalKey(
    Schema.Array(Schema.Literals(["owner", "maintainer", "member"])),
  ).annotate({
    description: "A role the member holds",
    cli: { commaList: true },
  }),
  verbose: Schema.Int.check(Schema.isBetween({ minimum: 0, maximum: 2 }))
    .pipe(Schema.withDecodingDefaultKey(Effect.succeed(0)))
    .annotate({ description: "Detail per step (at most 2)", cli: { short: "v", count: true } }),
  file: Schema.Array(pathArgument())
    .pipe(Schema.withDecodingDefaultKey(Effect.succeed(["acme.yaml"])))
    .annotate({ description: "The files to check", cli: { position: 1, variadic: true } }),
  filter: Schema.optionalKey(jsonArgument({ type: ["object", "boolean"] })).annotate({
    description: "A filter object or boolean",
    cli: { valueName: "FILTER_JSON" },
  }),
  dryRun: reserved.dryRun,
});
```

- **Value types and domains.** The package reads the argument's JSON Schema (`z.toJSONSchema`,
  `Schema.toJsonSchemaDocument`) to derive `valueType`, `possibleValues` (for `z.enum([...])` and `Schema.Literals`),
  and `domain` (`minimum`, `maximum`, `exclusiveMinimum`, `exclusiveMaximum`, `multipleOf`, `minLength`, `maxLength`,
  `pattern`, `format`, and inside a `json` argument `minItems` and `maxItems`, which make the tool declare `2.1`). Use `pathArgument()` for `valueType: "path"` and `jsonArgument` for `valueType: "json"` (a
  nested object, or any non-null JSON value). In Effect Schema, a number is `Schema.Finite` (`Schema.Number` also admits
  `NaN` and the infinities) and an integer `Schema.Int`.
- **Nested objects.** `jsonArgument(schema)` takes a schema of its library:

  ```ts
  // Effect Schema
  spec: jsonArgument(Spec).annotate({ description: "What to deploy" }),
  // zod
  spec: jsonArgument(Spec).meta({ description: "What to deploy" }),
  ```

  The argument's `domain` is the wire form of `Spec`, the handler gets its decoded type, and decoding reads the form that
  was published. Make it optional with `Schema.optionalKey(jsonArgument(Spec))` or `.optional()`. A domain holds no
  `$ref` (ATIP-0020 2), so a schema with an `identifier` annotation, a `Schema.Class` or a zod `.meta({ id })` is
  copied where it is used. `title`, `description`, `$comment` and `format` stay; other annotations that restrict nothing
  (`examples`, `default`, `x-` keys) are dropped, as is the `propertyNames` of `z.record(z.string(), ...)`. Each library
  publishes what its schema says of extra members: an Effect struct and `z.strictObject` refuse them, `z.object` drops
  them. For a `Date` in zod, convert the string (`z.iso.date().transform((text) => new Date(text))`, or a `z.codec`);
  Effect's `Schema.Date` arrives as a `Date`.

  `defineTool` throws, naming the operation, the argument, the member and the reason, for what a domain cannot say: a
  union (`Schema.NullOr`, `Schema.optional`, `Schema.Number`, a tagged union, a nullable zod object), a tuple, unique
  entries of a list, checked map keys, a pattern outside the profile, bytes, a recursive schema, a check the JSON Schema
  leaves out, and a value with no JSON form (`z.date()`, `z.bigint()`, `z.map()`, `z.set()`, `z.custom()`,
  `Schema.instanceOf`). A wrong nested value is refused with `INPUT_INVALID` whose `field` points at the member, such as
  `/spec/members/0/name`.

  `jsonArgument(domain?)` with a hand-written JSON Schema gives the handler plain JSON, checked against `domain`.

- **Required, optional and defaults.** An argument is `required: true` unless it is optional (`.optional()`,
  `Schema.optionalKey`) or has a default (`.default(value)`, `Schema.withDecodingDefaultKey(Effect.succeed(value))`).
  `Schema.optional` is refused: it also admits `undefined`, which JSON has no value for. A `boolean` argument and a
  `cli.count` integer argument are always optional and default to `false` and `0`. A default must be a JSON value a
  caller could send: one that fails the argument's own value type and domain (a default transformed off the wire type,
  such as `.default("42").transform(Number)`) is refused, and so is one that differs between two decodings (computed at
  each call). Declare such a default as an optional argument with the metadata `defaultNote: "..."`.
- **CLI metadata (`CliFacts`).** Pass `cli: { ... }` in the metadata for CLI-only facts (`ATIP-0033 3`): `position`
  (0-based positional operand index; absent means a `--kebab-case` option flag), `variadic` (`true` on the last
  positional array operand), `short` (single ASCII letter), `valueName` (placeholder in `--help`; omitted when equal to
  the upper-case snake name), `env` (environment variable fallback), `commaList` (split argv and `env` values on `,`),
  and `count` (each `--flag` increments an integer from `0`). `@monotide/atip/effect` adds `cli` and `defaultNote` to
  Effect's annotation types.
- **Every check is published.** A domain states every restriction of an argument's value (ATIP-0020), so `defineTool`
  refuses a check the argument's JSON Schema leaves out: a zod `.refine()` (before or after a `.transform()`), a check
  after a `.transform()` or `.pipe()`, an Effect filter without a JSON Schema or on the decoded side of a
  transformation, a pattern without the `u` flag (Effect publishes no pattern without it), and a restriction of a
  repeatable argument's list (`.max(3)` on the array). It also refuses a domain outside the profile of ATIP-0020 at any
  depth, such as a pattern with `.` or a `|` outside parentheses. Declare such a check as a validator. Options of a library
  string that its JSON Schema leaves to `format`, such as `z.url({ protocol })` or `z.jwt({ alg })`, are checked by the
  decoder and are not in the published domain.
- **Patterns.** A library's `\d` is published as `[0-9]` and its `(?:` as `(`, with the same meaning, so zod's date, time
  and email strings and Effect's `Schema.BigInt` define; nothing else in a pattern changes, and a hand-written domain is
  not rewritten. JSON Schema has no flags, so a pattern with `i`, `m` or `s` is refused: write both cases, as in `[Aa]`.
  An Effect pattern needs the `u` flag.
- **Shared arguments.** `sharedArgument(name, schema)` tags a schema so every operation using it under `name` lists
  `"name"` by string in `operation.arguments` and shares one definition in `tree.arguments` (`ATIP-0022 3.1`). An operation
  that uses it otherwise (optional where the others require it) is refused; declare its own argument instead.
- **Reserved arguments.** `reserved` provides the fixed-shape reserved arguments (`ATIP-0019 4.1`), listed by name in the
  operation document: `reserved.id`, `reserved.parent`, `reserved.where`, `reserved.sort`, `reserved.include`,
  `reserved.commit`, `reserved.planDigest`, `reserved.limit`, `reserved.cursor`, `reserved.all`, `reserved.dryRun`,
  `reserved.idempotencyKey`, `reserved.wait` and `reserved.timeout`. An operation that gives a reserved argument its
  own default or help text (such as `limit` with a default of 50 or `timeout` with `"10m"`), or requires it (such as
  `idempotencyKey`, see Idempotency keys), declares a normal field under that name with the reserved value type instead. The `fields` argument is never declared in `input`; it is
  added automatically when an output declares `fields` (`ATIP-0019 5.1`).
- **Constraints and validators.** Pass stateless relations in `constraints` (`atLeastOne`, `exactlyOne`, `atMostOne`,
  `requires(name, require, values?)`, `forbids(name, forbid, values?)`) and custom stateless checks in `validators`
  (`{ arguments, error, description, rejects, check }`, `ATIP-0023 1.1`).

## Outputs, field selection and CLI batches

Every operation declares at least one output in `outputs` (`ATIP-0022 5.3`). An output's schema (`OutputSchema`) can be a
zod schema, an Effect schema, or a plain JSON Schema object (`JsonSchema`). The package publishes a zod or Effect schema
as JSON Schema: zod's `$defs` entries and Effect's schemas with an `identifier` annotation are lifted into the
operation's `schemas` map and referred to as `#/schemas/<Name>`, and so are the `$defs` of a JSON Schema object. When a
JSON Schema object refers to a helper definition under `#/schemas/<Name>`, pass that helper in the operation's `schemas`
map. `defineTool` refuses a `$ref` of a JSON Schema object that would resolve to nothing (ATIP-0022 6.1): one that names
neither an entry of its `$defs` nor of `schemas`, one inside a `$defs` entry that points into the schema holding it, and
one to a `$defs` entry whose name is not letters and digits or is another schema's of the operation. Every published
schema keeps to the JSON Schema subset of ATIP-0022 7 rule 17: `defineTool` refuses `if`, `then`, `else`,
`unevaluatedProperties`, `unevaluatedItems`, `dependentRequired`, `dependentSchemas` and `dependencies`.

```ts
import { z } from "zod";
import { artifact, report, stream } from "@monotide/atip";

// A standard report, with optional field selection (ATIP-0030, ATIP-0029 1)
const listOutput = report(
  "MemberListReport",
  z.object({
    team: z.string(),
    members: z.array(z.object({ id: z.string(), name: z.string(), email: z.string() })),
  }),
  {
    schemaVersion: "1.0",
    fields: {
      records: "/members",
      keep: ["id"],
      paths: ["name", "email"],
      default: ["name"],
    },
  },
);

// A stream output: the end result schema and the event schema (ATIP-0045 1)
const buildOutput = stream(
  "BuildResult",
  z.object({ artifacts: z.int() }),
  "BuildEvent",
  z.object({ step: z.string(), status: z.enum(["started", "done"]) }),
);

// A CLI-only artifact output: raw bytes in text mode, structured JSON in --json mode (ATIP-0022 5.3)
const bundleOutput = artifact(
  "Bundle",
  "application/gzip",
  z.object({ sha256: z.string(), bytes: z.int() }),
);
```

- **Field selection (`fields`).** Declaring `fields: { records, keep?, paths, default? }` on a `report` output adds the
  reserved `fields` argument to the operation, checks requested paths against `paths` (and one key deep into map
  objects, ATIP-0030 3), projects each record at the RFC 6901 pointer `records`, and sets `meta.fields` to the kept paths.
  Each answer is cut by the declaration, and the `default`, of the output it follows: the one its `output` names, else the
  first without `batch: true` (ATIP-0030 6). An answer of an output that declares no `fields` is not cut. Which output
  answers is known only after the handler, so before it only a path that no output selects is refused. A path that another
  output selects, but the answered one does not, is refused after the handler on a `read`, a dry run and a preview. After
  an effect nothing can be refused: that answer is given whole, without `meta.fields`.
- **CLI batches (`batch`).** A `read` or `write` operation can accept an array or NDJSON stream of input documents via
  `--input` on the CLI (`ATIP-0047 2`) by declaring `batch: { name, schema, when?, maxItems }` on `defineOperation`.
  Every item is validated through steps 1–3 before item 0 runs; if item $k$ fails at runtime, the batch stops and
  answers `BATCH_INCOMPLETE` with items $0 \dots k-1$ (`written` or `unchanged`), item $k$ (`failed`), and items $k+1
  \dots$ (`skipped`).
  An item with an `idempotencyKey` is the single request with that key (`ATIP-0047 2.5`): a repeated batch, or a single
  call, gets the `status` and `data` of its first run without running it again (see Idempotency keys). Its `data` is what
  the single call answers, field selection applied; the report keeps nothing else of that answer (accepted work,
  warnings, a page, next steps).

## Errors and warnings

A tool-defined error code follows `<SUBJECT>_<CONDITION>` (`ATIP-0002 2.1`), where the condition is one of the fifteen
condition words in `CONDITIONS`. The condition fixes `refused` (`true` for precondition refusals, `false` for
`FAILED`, `INCOMPLETE` and `TIMEOUT`) and the default `retryable` (`ATIP-0002 2.2`). Only `FAILED`, `INCOMPLETE` and
`TIMEOUT` codes may set `retryable` in `defineError`.

```ts
import { CoreErrors, defineError, defineWarning } from "@monotide/atip";

export const MemberNotFound = defineError({
  code: "MEMBER_NOT_FOUND",
  meaning: "No member has this id",
  fix: "List the members of the team",
  reasons: {
    NEVER_EXISTED: { meaning: "No member ever had this id", fix: "members.list shows the ids" },
    ARCHIVED: { meaning: "The member was archived", fix: "Ask the directory to restore it" },
  },
});

export const MemberArchived = defineWarning({
  code: "MEMBER_ARCHIVED",
  meaning: "The member was archived; the report shows it as it was when archived",
  fix: "Ask the directory to restore it, if it should be active",
});
```

- **Failing in a handler.** Call `MemberNotFound.fail({ message, reason?, field?, hint?, expected?, received?,
  suggestions?, details?, extensions?, data?, next?, warnings?, work?, retryAfter? })` to return a typed `Effect` failure. If the
  error declares `reasons`, TypeScript restricts `reason` to its keys. On a refusal (`refused: true`), `data` and
  `meta.work` are never emitted (`ATIP-0002 1.3`, `9.3`). On a retryable code, `retryAfter` is `error.retryAfter`, the
  seconds after which a repeat may succeed, and over HTTP also the `Retry-After` header (`ATIP-0014 3`). A
  `FAILED` code that reports a negative verdict of an operation that ran to completion declares `verdict: true`
  (`ATIP-0002 5.1`). `received` is for a refusal of a value the tool knows holds no secret: the package itself sets none, and
  repeats no value of the request in a `message`, `hint`, `suggestions` or `details` it writes (`ATIP-0006 1.1`), so a
  `received` of yours is the only echo an answer carries. `extensions` holds your own members of the error object, for a
  caller that knows this tool: `extensions: { "x-acme-blocked-by": ["take_1"] }` is `error["x-acme-blocked-by"]`
  (`ATIP-0004 3.1`). An item of `details` takes it too. A name outside `^x-[a-z][a-z0-9-]*$` is a defect. The steps the package writes (`meta.next`, the hint of `PLAN_STALE`, the next page of a
  listing) carry the request's validated arguments so that a caller can follow them: a tool whose operation takes a secret argument
  must not rely on them, and should keep that operation out of paging and of a destructive preview (`ATIP-0006 1.1`). The hint of
  `CURSOR_INVALID` is prose.
- **Core codes (`CoreErrors`).** Every handler's error channel also accepts `CoreErrors.<CODE>.fail(...)` (such as
  `CoreErrors.CURSOR_INVALID` or `CoreErrors.UNVERIFIABLE`, also exported as `Unverifiable` and `SkillNotFound`). The
  types admit every core code, but an operation answers one only if it implies or lists it (below). To
  customise a core code's registry `meaning` or `fix`, pass your own `defineError({ code: "CURSOR_INVALID", ... })` in
  `defineTool({ errors: [...] })`.
- **Warnings.** Call `MemberArchived.warn(message, field?)` and attach the warning via `answer(data, { warnings: [...] })`
  or a failure's `warnings` detail. Pass all warning definitions to `defineTool({ warnings: [...] })` so `schema` can
  serve the warning registry.

### Which codes an operation may answer

A failure of the handler, the `context` resolver, a destructive `plan` or `commit`, or a reconciler is answered only with
a code of its operation (`ATIP-0022 5.2`):

| Allowed                            | Codes                                                                                                                                             |
| ---------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------- |
| what the operation's catalog lists | its `errors`, validator codes, constraint codes and reconciliation code                                                                           |
| always                             | `INPUT_INVALID`, `INPUT_CONFLICT`, `INPUT_TOO_LARGE`, `OPERATION_NOT_FOUND`, `OPERATION_REQUIRED`, `AUTHENTICATION_REQUIRED`, `INTERNAL`          |
| with a feature of the operation    | `PLAN_STALE` (`commit` or `planDigest`), `CURSOR_INVALID` (`cursor`), `IDEMPOTENCY_KEY_CONFLICT` (`idempotencyKey`), `BATCH_INCOMPLETE` (a batch) |

Every other code is undeclared, one of another operation or of `defineTool({ errors })` included. To answer it, list it
in the operation's `errors`. `authorize` and `authenticate` are not judged this way (see Authorization); list what
`authorize` answers in each operation's `errors` so the catalog says it.

### An undeclared failure

An undeclared failure is answered as a handler that throws: `INTERNAL`, `an unexpected defect`, `refused: false` (HTTP
`500`, CLI exit `1`, MCP `isError`). Nothing of the failure reaches the caller: no code, message, field, data, warnings
or next step. An `INTERNAL` that the code returns is treated the same way, so its message and data are dropped. A batch
item fails with `INTERNAL` and the rest are skipped; a stream keeps the events it sent and ends in `INTERNAL`; a monitor
loses its `work`, so an MCP `tasks/get` answers an internal error, and a monitor therefore lists every code its work can
end with, and its code for an unknown id.

The defect hook (`defect` of `handle` and `handleBatch`, `observe` of `fetchHandler` as `error`) receives an
`UndeclaredFailure` with `operation`, `code` (`(malformed code)` for a string that is no error code), `cause`,
`requestId` (the `x-request-id` that `requestMeta` returned, when it is 1 to 128 letters, digits, `.`, `_`, `:` or `-`)
and `message`. `cause` is the raw failure: written as it is to a log or a trace, it can carry a person's text or a
secret, so log `operation`, `code` and `requestId`. Without a hook that receives it and returns, the `message` is written
as one line on stderr.

## What a handler is given

A handler takes one object and names what it uses, `({ call, input }) => …` (`Asked<Input, Event>`):

- `input` is what the input schema decoded, with its defaults filled and typed by the declaration.
- `call` is the call itself (`OperationContext`): `operation`, `binding`, `caller`, `request` (the arguments as they were
  given), `context` (what the operation's `context` resolver answered), `progress` and `emit`.

Every other piece of an operation that is given more than the `input` takes its object the same way:

| Piece                                    | Is given                                                                          |
| ---------------------------------------- | --------------------------------------------------------------------------------- |
| a handler, `plan`, `reconcile`           | `{ call, input }`                                                                 |
| `commit`                                 | `{ call, input, plan }`: `plan` is what its `plan` answered (`AskedCommit`)       |
| `context`, `resolve`                     | `{ call, input }`: `call` without `context`, `progress` and `emit` (`AskedEarly`) |
| a validator's `check`, `inspect`, `text` | one value: the input, the input, the data                                         |

## Answers, paging and next steps

A handler can return plain output `data` or wrap it in `answer(data, extras)` (`ATIP-0001 1.5`) to populate `meta`:

```ts
import { Effect } from "effect";
import { answer } from "@monotide/atip";

// Inside a handler:
return Effect.succeed(
  answer(
    { team: input.team, members: [ada, grace] },
    {
      page: { returned: 2, nextCursor: "bWVtYmVyOjI", total: 3 },
      warnings: [MemberArchived.warn("member 3 was archived", "/items/2")],
      next: [
        { operation: "members.get", arguments: { id: "1" }, reason: "the first member in full" },
      ],
    },
  ),
);
```

On a tool that declares `2.0`, when `page.nextCursor` is set the core automatically appends a step `{ operation,
arguments: { ...request, cursor: nextCursor }, reason: "the next page" }` to `meta.next` (`ATIP-0028 1`); on `2.1`,
`meta.page.nextCursor` carries the continuation cursor alone. `AnswerExtras` also accepts `work`, `truncated`,
`coverage`, `output` (required when an operation declares more than one non-batch report output) and `unchanged` (marks
a CLI batch item as `status: "unchanged"`).

`meta.context` (`ATIP-0001 1.6`) comes only from the operation's `context` resolver: the values of the context arguments it
uses (a workspace, an account), given or resolved from the environment. It runs after validation and before an
idempotency key is reserved; its result is `meta.context` on every answer from then on, `call.context` in the
handler, and part of a key's scope, so one key in two contexts is two keys. A failure it answers refuses the request
before the handler runs. A cursor is bound to the context too (`ATIP-0028 1.2`): a handler that issues cursors binds
`call.context` into them and refuses one from another context with `CURSOR_INVALID`.

```ts
defineOperation(
  {
    operation: "deploys.create",
    // ...
    context: ({ call, input }) =>
      Effect.succeed({ account: input.account ?? accountOf(call.caller) }),
  },
  ({ call, input }) => deploy(call.context?.["account"], input),
);
```

## Preview and commit for destructive operations

An operation with `effect: "destructive"` must include `commit: reserved.commit` and `planDigest: reserved.planDigest`
in its `input` and pass a two-part `{ plan, commit }` handler (`DestructiveHandler`, `ATIP-0041 1`):

```ts
const memberPrune = defineOperation(
  {
    operation: "members.prune",
    summary: "Delete member records of a team older than a date, after a preview",
    effect: "destructive",
    idempotency: "replay-safe",
    input: z.object({
      team,
      before: z
        .string()
        .regex(/^[0-9]{4}-[0-9]{2}-[0-9]{2}$/u)
        .describe("Delete records dated before YYYY-MM-DD"),
      commit: reserved.commit,
      planDigest: reserved.planDigest,
    }),
    outputs: [
      report(
        "PruneReport",
        z.object({
          team: z.string(),
          before: z.string(),
          committed: z.boolean(),
          planDigest: z.string().optional(),
          effects: z.array(
            z.object({ action: z.string(), target: z.string(), detail: z.string() }),
          ),
          deleted: z.int().optional(),
        }),
      ),
    ],
    examples: [{ team: "core", before: "2020-01-01" }],
  },
  {
    plan: ({ input }) =>
      Effect.succeed({
        data: { team: input.team, before: input.before },
        effects: [{ action: "delete", target: "members/2019-12.jsonl", detail: "388 records" }],
        staleMessage: "the plan changed since the preview; nothing was deleted",
      }),
    commit: ({ input, plan }) =>
      Effect.succeed({
        team: input.team,
        before: input.before,
        effects: plan.effects,
        deleted: 388,
      }),
  },
);
```

- When called without `commit: true`, the core runs `plan`, computes `planDigest` (`sha256:<hex>` over RFC 8785 JCS
  canonical JSON via `planDigest` / `canonicalJson`, unless `plan.digest` provides one from a backend), and returns a
  preview envelope with `committed: false`, `planDigest`, `effects`, and the commit step in `meta.next[0]`. The digest
  leaves `idempotencyKey` out, so a commit may carry a key that its preview did not.
- When called with `commit: true` and `planDigest`, the core re-runs `plan` first. If the digest differs from
  `input.planDigest`, it refuses with `PLAN_STALE` before `commit` runs. If it matches, it runs `commit` and sets
  `committed: true` on the report.

## Accepted work and monitors

A long-running start operation declares `async: { monitor, reason? }` (`ATIP-0044 1.1`), where `monitor` names a `read`
operation in the same tool that takes `wait` (`reserved.wait`) and `timeout` (`reserved.timeout` or a custom string
argument named `timeout`):

```ts
// In deploys.create (declares async: { monitor: "deploys.get", reason: "wait for the deployment to end" }):
return Effect.succeed(
  answer(
    { id: "d-7f3a", environment: input.environment, state: "accepted" },
    {
      work: { id: "d-7f3a", createdAt: "2026-12-01T09:00:00Z", updatedAt: "2026-12-01T09:00:00Z" },
    },
  ),
);
```

The core sets `meta.work` to `{ id: "d-7f3a", state: "working", createdAt, updatedAt }`, prepends the monitor step
(`{ operation: "deploys.get", arguments: { id: "d-7f3a", wait: true }, reason }`) to `meta.next`, and over HTTP
returns status `202 Accepted` with `Location` naming the monitor's route. When the monitor operation answers with
`work: { id, state: "working", … }` and `wait` was not `true`, the core also prepends the `wait: true` step to
`meta.next`; when the monitor fails with a `TIMEOUT` code and includes `work`, the core appends a `"wait again"` step
(`ATIP-0044 1.2`). Over HTTP a `TIMEOUT` is answered `503`, which a gateway passes on with its body, and a tool that
registers such a code declares `contractVersion` `"2.1"` (`ATIP-0014 3`).

While it waits, a monitor reports how the wait goes with `yield* call.progress(message)`, such as the work's state each
time it changes. MCP sends each report as a `notifications/progress` when the caller gave a `progressToken`
(`ATIP-0054 2.1`); the CLI and HTTP drop it. It is a report, not a control channel: it answers nothing and
never fails.

## Streams

An operation with a `stream(name, resultSchema, eventName, eventSchema)` output emits its events with
`call.emit(event)` (`ATIP-0045 1`):

```ts
({ call }) =>
  Effect.gen(function* () {
    yield* call.emit({ step: "compile", status: "started" });
    yield* call.emit({ step: "compile", status: "done" });
    return { artifacts: 2 };
  });
```

If the request is refused before the first event, the core returns a normal failure envelope (HTTP 4xx/5xx, CLI exit 2).
Once `call.emit` is called (or the handler finishes without refusing), the core emits a `start` item, each `event`
item, and an `end` item whose `result` is the final success or failure envelope:

- **CLI (`--json`):** NDJSON lines on stdout; exit status comes from `end.result`.
- **HTTP:** `200 OK` with `Content-Type: text/event-stream` (`event: start|event|end` and `data: <JSON>`).
- **MCP:** `tools/call` emits one `notifications/progress` per `event` when the caller supplies `_meta.progressToken`,
  and returns `end.result` as the `tools/call` result.

## Idempotency keys

Operations that take `idempotencyKey: reserved.idempotencyKey` require an `idempotency` store on `defineTool`
(`ATIP-0043 1`). The package ships `memoryIdempotencyStore()` for single-process tools and exports the `IdempotencyStore`
interface (`reserve`, `claim`, `settle`, `release`, `markUnknown`) for persistent or multi-process backends. Each method
is an Effect that fails with a `StoreFailure`, and may need services of the host:

```ts
const tool = defineTool({
  name: "acme",
  version: "1.0.0",
  level: "L2",
  operations: [...],
  idempotency: memoryIdempotencyStore(),
});
```

Keys are scoped to `[tool, operation, caller, context, idempotencyKey]` (`ATIP-0043 1`, `ATIP-0007 2.1`), the context being what
the operation's `context` resolver returned (see Answers, paging and next steps). Repeating a request with the same
key and the same document replays the settled envelope; reusing the key with another document is refused with
`IDEMPOTENCY_KEY_CONFLICT`. A request that changes nothing, with `dryRun: true` or a destructive operation's preview, uses
no key (`ATIP-0043 1` step 7): it always runs, and the same key then starts the write.
A batch item and a single call with one key share it (`ATIP-0047 2.5`): an item whose key conflicts, or whose unknown
outcome cannot be reconciled, fails that item and stops the batch with `BATCH_INCOMPLETE`. A store gets the envelope to
`settle` with `unchanged: true` beside it when the answer was `unchanged`, and returns it as it was given.

A key is bound to the input document as the caller sent it (`ATIP-0043 1` step 1), not to decoded values, so another
date, set, `bigint` or `fields` is another request. `idempotencyKey` is left out, and an absent argument is filled with
its schema default when sending that default gives the handler the same value; a transformed default is not filled, nor
is a default inside a nested value. Without a schema default, leaving an argument out and giving it empty (`false`, a
count of `0`, `[]`) are one request (`ATIP-0019 1.1` gives both the same meaning), where the empty value decodes to
itself. So a write that clears a list with `[]` can be answered by the replay of an earlier request that left the list
out, and not run: a handler that tells the two apart takes an enum or an argument of its own. A key stored by 0.6.0
replays when every argument decodes to itself and no `fields` were given; otherwise it answers
`IDEMPOTENCY_KEY_CONFLICT`, so look for the first effect before using a new key.

When the first request ends, its key leaves the in-flight state one of three ways, and the
requests waiting on it learn which (none waits forever):

- **Settled:** the operation answered (a success, or a failure that ran). A repeat gets that answer.
- **Released:** nothing happened: the operation refused (`error.refused: true`, `ATIP-0008 2`), or a destructive
  operation's `plan` broke, which makes no effect. A repeat runs again.
- **Unknown:** the handler (or a destructive operation's `commit`) broke, with a throw, a defect or an undeclared
  failure, after the package entered it, so the work may have started (`ATIP-0043 1` step 5). A handler that knows
  nothing happened says so with a declared refusal.

An unknown key stays reserved and bound to its payload, whatever the operation: a repeat with other arguments is
refused with `IDEMPOTENCY_KEY_CONFLICT` and starts nothing. One repeat with the same arguments at a time claims the key
back to in-flight; repeats that arrive meanwhile wait for it as for any key in flight. A `replay-safe` operation
without `reconciliation` runs again under the claim, since running it again makes no further effect (`ATIP-0008 3`);
if that run does nothing, as when it is refused, the key stays unknown (`ATIP-0043 1` step 8).
An operation with `reconciliation` calls `reconcile` (optional), which asks the system that holds the effect:
`{ outcome: "done", data }` settles the key with that answer, and `{ outcome: "not-started" }` runs the work under
the claim. `{ outcome: "unknown" }`, no `reconcile`, or a `reconcile` that breaks or fails undeclared (a returned
`INTERNAL` included) puts the key back to unknown and refuses the repeat with the operation's `REQUIRED` code (`refused: true`, `retryable: false`), naming the inspection step in `hint` and
`meta.next`:

```ts
const ReconciliationRequired = defineError({
  code: "RECONCILIATION_REQUIRED",
  meaning: "The first request with this idempotencyKey may have started the deployment, and nothing says whether it did",
  fix: "Look for the deployment in deploys.history (meta.next); deploy with a new key only if it is not there",
});

// in defineOperation({ ... }) of deploys.create
reconciliation: {
  error: ReconciliationRequired,
  inspect: () => ({ operation: "deploys.history", arguments: { group: "production" }, reason: "see whether the deployment was recorded" }),
  // optional: ask the deploy queue (your own client) what became of the key's deployment
  reconcile: ({ input }) =>
    queue.lookup(input.idempotencyKey).pipe(
      Effect.map((queued) => (queued === undefined ? { outcome: "unknown" } : { outcome: "done", data: queued })),
    ),
},
```

`defineOperation` requires `reconciliation` of an operation that takes `idempotencyKey` and is not `replay-safe`; a
`replay-safe` operation may leave it out. `defineTool` checks that `inspect` names a `read`
operation of the tool. The package cannot tell whether a request under another key is the same work: the handler
checks the system that holds the effect before it starts work under a new key (`ATIP-0043 1` step 5).

A store shared by processes keeps one row per key, `{ scope, fingerprint, state: "in-flight" | "settled" | "unknown",
answer? }` (`IdempotencyRow`), reserves a key and claims an unknown one atomically (`claim` turns an `unknown` row
`in-flight` for exactly one caller), and takes for `unknown` a row whose process died in flight.
`packages/atip/test/cli.ts` keeps its rows as files in the working directory.

A store that is down fails with `new StoreFailure({ cause })`:

```ts
const settle: IdempotencyStore<Database>["settle"] = (scope, answer) =>
  Effect.gen(function* () {
    const database = yield* Database;
    yield* database.settleKey(scope, answer);
  }).pipe(Effect.mapError((cause) => new StoreFailure({ cause })));
```

The caller then gets `INTERNAL` without the text of the store, and the `cause` goes to the `defect` hook (`observe` on
HTTP). A defect of a store, and a method that interrupts itself, are answered and reported the same way. When the key could not be looked up, the message says that the request started nothing. When the
answer could not be settled, it says that nobody knows whether the work was applied, since a store may keep its row in the
transaction of the work; the key is marked unknown. A refusal is answered as it is.

An operation that takes no request without a key declares the key as a required field (`ATIP-0043 1` step 10). Its
document, the `Idempotency-Key` header of `openapi.json` and the input type of a generated client then require it:

```ts
const KeyRequired = defineError({
  code: "IDEMPOTENCY_KEY_REQUIRED",
  meaning: "A charge is made only under a key",
  fix: "Make a new key and send it with the charge",
});

// in defineOperation({ ... }) of charge
input: z.object({
  amount: z.int().describe("Cents"),
  idempotencyKey: z.string().regex(/^[!-~]{1,255}$/u).describe("The key of the charge"),
}),
errors: [KeyRequired],
```

A request without the key is refused with `IDEMPOTENCY_KEY_REQUIRED` (HTTP `400`) when the operation lists that code in
`errors`, otherwise with `INPUT_INVALID`, reason `MISSING_ARGUMENT` (HTTP `422`). Beside other problems of the input, the
first one gives the refusal its code and each item of `details` has its own. List the code in every operation of the tool
that requires the key, so that a missing key has one code throughout. With `mcpFillsKeys` the MCP server shows
neither the argument nor the code and gives the key itself.

A key is 1 to 255 printable ASCII characters (no space, no control character; `^[!-~]{1,255}$`); any other is refused with
`INPUT_INVALID`, reason `INVALID_VALUE`, at `/idempotencyKey`.

## Authorization

`defineTool({ authorize })` is the one place a request is authorized, on every binding and for every operation of the
tool. The core asks it after the input document passed validation and before any code of the operation: before the
`context` resolver, before an idempotency key is reserved, before a handler, a stream or accepted work starts. On a CLI
batch it asks for every item, in order, before any item runs.

```ts
const Denied = defineError({
  code: "ACCESS_DENIED",
  meaning: "The caller may not do this",
  fix: "Ask for access",
});

export const acme = defineTool({
  // ...
  authorize: ({ operation, arguments: args, caller }) =>
    Effect.gen(function* () {
      const policy = yield* Policy;
      if (!(yield* policy.allows(caller, operation, args["id"])))
        return yield* Denied.fail({ message: "not yours" });
    }),
  authorizeTimeout: 2000,
});
```

| Option               |                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| -------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `authorize(request)` | `request` is `{ operation, binding, caller?, request, arguments }`: the `ContextRequest` a `context` resolver gets, plus `arguments`, the validated document with its defaults filled (what the handler receives; `request` is the document as given). It is an Effect that succeeds to proceed, or fails with a `ToolFailure` of a code in the tool's registry (`Denied.fail(...)` of an error the operations list in `errors`). |
| `authorizeTimeout`   | Milliseconds `authorize` has to answer. Without it the core waits as long as `authorize` takes. Only with `authorize`.                                                                                                                                                                                                                                                                                                            |
| `authorizeDiscovery` | `true` asks `authorize` about `schema`, `skills.list` and `skills.get` too; default `false`. Only with `authorize`.                                                                                                                                                                                                                                                                                                               |
| `tool.authorizes`    | `true` when the tool has an `authorize`; a host that must not serve without one checks it before it starts.                                                                                                                                                                                                                                                                                                                       |

A refusal answers as a handler that refused before any effect: the envelope of the code, its HTTP status (a `DENIED` code is
`403`, ATIP-0014 Table T3), an MCP error result, CLI exit `2`. The check fails closed: only a success without a value proceeds. A defect
of `authorize` answers `INTERNAL` (as one of a handler does; `500`, saying only `an unexpected defect`: what
was thrown reaches the host through `observe`'s `error`, never the caller), and so do no answer within
`authorizeTimeout` (`authorize` is interrupted, and nothing runs), a value, a failure that is no `ToolFailure`, and one of a
code in no registry. The core has no `UNAVAILABLE` code (ATIP-0002 4.1 names only the condition, which a tool defines for
itself): a tool that wants `503` when its authorization service is down fails with its own `*_UNAVAILABLE` failure in
`authorize`.

## The bound of a request body

Every operation document carries `input.maxBytes` (ATIP-0022 5.1); an operation that declares none has `65536`, and the
discovery builtins `4096`. That one bound applies to a JSON body on HTTP (a declared `Content-Length` over it is refused before
a byte is read; a body without one is cut at the chunk that passes it: `413`, `INPUT_TOO_LARGE`, reason `TOO_MANY_BYTES`), to
the arguments of an MCP call and to every CLI `--input` source, so no body is unbounded and the package has no other,
tool-wide bound.

A body also has a time. `fetchHandler({ bodyTimeout })` gives the whole body that many milliseconds (default `30000`; a
positive finite number, else `fetchHandler` throws), counted from when the handler receives the request until the last byte.
A body not complete by then is refused `408` with `Connection: close`, `INPUT_INVALID`, reason `BODY_TIMEOUT` and `field`
`""`, its reader is cancelled, nothing of it is echoed and the handler does not run (ATIP-0038 2.1); `observe` is told. The
deadline is the same for every operation: no operation lowers it, and no `maxBytes` lengthens it. The checks that need no body (the
method, a missing or wrong `Content-Type`, the query string, a declared `Content-Length` over `maxBytes`) come first and keep their
status. The time counts from the receipt of the request, so a slow `authenticate` spends it: size `bodyTimeout` for the slowest
`authenticate` plus the slowest body you accept, and know that an `authenticate` slower than `bodyTimeout` makes every request with
a body `408`.

## Adapters and derived surfaces

`defineTool` builds the full CLI catalog first and projects it per binding (`tool.catalog(binding, stdio?)`,
`ATIP-0025 2.1`). Every binding serves the built-in `schema` operation (`ATIP-0022 1`) and, at `level: "L2"`, `skills.list`
and `skills.get` from `defineTool({ guides })` (`ATIP-0046 1`), each guide `{ id, description, text, full? }`.

| Binding  | Adapter & options                                                                                                                                          | What the binding projects and derives                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| -------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **CLI**  | `runCli(tool, argv, io = processIo()): Effect<number, never, R>`                                                                                           | Keeps `cli` argument metadata, `artifact` outputs, `batch` outputs, and `path` arguments. Parses `<tool> <words...>`, flags, operands, `cli.env`, and `--input <JSON\|FILE\|->`. Prints one compact JSON envelope line (or NDJSON stream) with `--json`, or human text mode without `--json`. Returns exit status `0` (`ok: true`), `1` (`refused: false`), or `2` (`refused: true`).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| **HTTP** | `fetchHandler(tool, { base?, authenticate?, open?, challenge?, cache?, requestMeta?, observe?, bodyTimeout? }): (Request) => Effect<Response, never, R>`   | Drops `cli` metadata, `batch` outputs, `artifact` outputs, and any operation taking a `path` argument. Serves every operation at its route under `{base}/{surface}` (`GET /v1/members`, `GET /v1/members/{id}`, `POST /v1/members`, `PATCH`, `DELETE`, `QUERY` for a read with a body, `POST` for a custom action), the control arguments in the query string, `idempotencyKey` as the `Idempotency-Key` header, and the rest as a JSON body; answers failures as `application/problem+json` (RFC 9457) with the status of Table T3 (`201` with `Location` for a create, `202` with `Location` for accepted work, `Retry-After` on a code with `retryAfter`), `Allow` on `OPTIONS` and `405`, `Link: rel="next"` on a paged `GET`, streams via `text/event-stream`, and serves `GET {base}/{surface}/schema`, `GET {base}/{surface}/openapi.json` (`tool.openApi()`) and `GET /.well-known/api-catalog` (RFC 9727), with `Cache-Control` and an `ETag` from `cache: { maxAge = 60, private?, etag? }`. A request is answered for the first step of Table T10 it fails: the credential, the route, the caller, the method, the media type, the query string, the `Idempotency-Key`, the size, the body. `authenticate` returns `{ caller }`, `{ refused: FailureDetails }` for a credential that is not valid (reason `INVALID` or `EXPIRED`), or `{ missing: FailureDetails }` for a request without one (reason `MISSING`); `open` lists the operations that answer a request without a caller (typically `schema`, `skills.list` and `skills.get`), every other one answers it, and an unknown route, `401` with `AUTHENTICATION_REQUIRED` and `WWW-Authenticate: <challenge>`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| **MCP**  | `mcpHandler(tool, { stdio?, caller?, instructions?, session?, hidePlanDigest?, discoveryTtlMs?, perCaller?, describeOperations?, tasks? }): McpHandler<R>` | Drops `cli` metadata, `batch` outputs, and `artifact` outputs; keeps `path` operations only when `stdio: true`. `schema` without arguments answers the tree without the entries of collections' operations, which `tools/list` names, and a step in `meta.next` to the first collection (`ATIP-0022 3.1`); a tool with `groups` answers so on the CLI and HTTP too. Speaks MCP `2026-07-28` alone: no handshake, every request carries the protocol version and the client's capabilities in `_meta` (without them, an `initialize` among them, `-32602`; another version `-32022`), and it answers `server/discover` (with the server's info in `_meta`), `tools/list` and `tools/call`, each result with `resultType: "complete"`. `instructions` is the tool's own text, put after the first line of the server's `instructions`. `session` names the party whose plans are remembered (ATIP-0041 1.6); with `hidePlanDigest`, what that party is shown leaves `planDigest` out (1.7), so replicas then need one `plans` store between them (`defineTool`'s, in memory by default). `discoveryTtlMs` is the `ttlMs` of `server/discover` and `tools/list`, 60000 by default (ATIP-0012 3.1). `tools/list` (`tool.toolsList()`) is the tools `read`, `write` and `destructive` that have an operation, each taking `{operation, arguments}` with `operation` an `enum` of the operations of its effect; discovery is `read` with `{"operation": "schema"}`. An operation called through another effect's tool is refused with `INPUT_INVALID`, reason `WRONG_TOOL`. Returns the envelope in both `structuredContent` and `content[0].text`. At L2 it serves the guides through the Skills extension (`skills/list`, `skills/get`) and as resources (`resources/list`, `resources/templates/list`, `resources/read`): each guide is `skill://<id>`, its `SKILL.md` the guide's text under a `name`/`description` frontmatter, its full material `references/full.md` (`ATIP-0053 1`). With an `async` operation it offers the Tasks extension (`ATIP-0055 2`): a client that declares it gets a `CreateTaskResult` for accepted work, and `tasks/get`, `tasks/update` and `tasks/cancel` answer from the monitor, the first one, in declared order, whose answer carries `meta.work` with the `taskId` (so work ids are unique across monitors); `tasks: { ttlMs?, pollIntervalMs? }` are the deployment's task settings. `mcp.handle(message, notify?)` answers one JSON-RPC message; `mcp.serveStdio(input, write)` serves newline-delimited stdio. |

With `authenticate`, a 401 carries `WWW-Authenticate`: `challenge` (a string, default `Bearer realm="<tool name>"`) for a
request that presents no credential, and for an invalid, expired or replayed one (RFC 6750 section 3) the same plus
`, error="invalid_token"` when the scheme is Bearer; give a Bearer `challenge` at least a `realm`. Another scheme is sent
as it stands. A request without a caller gets the same 401 for an unknown route and for a closed operation, naming no
operation.

When `authenticate` cannot judge a credential because something it needs is down (the issuer's keys, a directory), it
fails with `IssuerDown.fail({ message, retryAfter: 5 })` instead of answering `{ refused }` or `{ missing }`: a `ToolFailure` of a
code the tool registered whose condition is `UNAVAILABLE`. Its `message` reaches the caller as written: build it without the cause
("the credential cannot be checked now", not the error that was thrown, which may name a host or hold a secret). The request is then answered with that code's status (`503`,
`Retry-After` when `retryAfter` is given), without `meta.operation` and without `WWW-Authenticate`, on every route, an open route
and the discovery routes included, because a request that presents a credential is never served as one without a caller
(ATIP-0038 1.4). A refused credential stays `401`: this answer is only for "could not check". A failure of any other code, of a
code in no registry, or a value that is no `ToolFailure`, is a defect: `500` `INTERNAL`, and the value goes to `observe`.

`requestMeta(request)` answers `x-` members (`x-request-id`, say) that the handler adds to the `meta` of every envelope and
problem it answers, the `end` result of a stream included. A key outside `^x-[a-z][a-z0-9-]*$` cannot be seen when the
handler is defined (the function runs per request), so that request is answered `500` `INTERNAL` without the members and
`observe` is told. `observe(event)` is called once per request when its response is built (once the stream has ended, for a
stream), with `{ request, operation?, status, code?, error? }`: `operation` once the route and method select one, `code` the
`error.code` of a failure envelope, and `error` the first value a handler, a `context` resolver, `authorize`, `authenticate`
or `requestMeta` threw (the answer says `INTERNAL` and nothing more), or the `UndeclaredFailure` of an undeclared failure
(see Errors and warnings). It cannot change the response, which waits for it: a defect of
`observe` is written to `console.error` and the response goes out. A request whose caller left before it was answered is
observed once with status `499`, and a write that ran to its end all the same with the status of its answer. A defect of `authenticate` is answered `500` `INTERNAL` and observed.

You can also call the transport-free core directly with `tool.handle(binding, { operation, arguments }, context?)` and
`tool.handleBatch(operation, items, context?)`, both Effects, and render a step of `meta.next` into a request of a binding with
`renderCliStep(catalog, step)`, `renderHttpStep(catalog, step, base)` (`{ method, path, headers, body? }`) and
`renderMcpStep(catalog, step)`. `renderHttpStep` throws for an `id` or `parent` that cannot travel in a path: one
outside `^[A-Za-z0-9._~:@-]+$`, `.` or `..`, or the verb of a collection action, which the path would name instead
(`ATIP-0037 4` step 1).

A server that must judge a request before the core does has the two checks the core uses.
`constraintFailure(operation, args, naming?)`, with `operation` from `tool.catalog(binding).operations`, answers the
refusal of the first declared constraint that `args` break (`ATIP-0023 1.1`); with `naming`, only of the constraints that
name that argument, which is what a server asks before it adds one to a call. `routeResolver(tool.catalog("http"), base)`
answers a function from a request's path to the route it names (`ATIP-0037 1.3`), with its operations and `id` and
`parent`.

A Fetch `Request` holds the path its runtime reduced: Bun, Deno and Workers remove dot-segments before the handler sees
them, so `/v1/members/..` is answered as `/v1/` (`ATIP-0037 1.3`). The handler reduces nothing of its own.

## Services, spans and callers that leave

A handler, a hook and a store method may each need services of the host (`R`). `defineTool` joins those of the
operations, `authorize`, `idempotency` and `plans` into the `R` of the `Tool<R>`, and `fetchHandler` adds those of its
own hooks. A handler is a function from a request to an Effect that still needs them, so the host provides them around
that Effect, and each request may get its own:

```ts
class CurrentRequest extends Context.Service<CurrentRequest, { readonly id: string }>()(
  "acme/CurrentRequest",
) {}

const acmeHttp = fetchHandler(acme, {
  requestMeta: () => Effect.map(CurrentRequest, ({ id }) => ({ "x-request-id": id })),
});

// for one request: every hook, store method and operation of it, a stream's included, reads this value and no other
const served = (request: Request) =>
  acmeHttp(request).pipe(
    Effect.provideService(CurrentRequest, { id: crypto.randomUUID() }),
    Effect.withSpan("acme.request"),
  );
```

- **On a host that runs Effect,** run `served(request)` inside the request's own Effect. With Effect's `HttpServer`, take
  the request with `HttpServerRequest.toWeb` and answer with `HttpServerResponse.fromWeb`. The span of every hook lies
  under the span the Effect runs in.
- **On a host without a runtime** (`Bun.serve`, a worker, a test), `toWebHandler(served)` is `(request) =>
  Promise<Response>`. `toWebHandler(handler, services)` takes the `Context` of the services that every request shares.
- **On MCP,** `mcpHandler(tool).handle(message)` is an Effect for each message, provided the same way.
- **A caller that leaves** interrupts the request (`toWebHandler` does it from the request's `signal`): the hooks, the
  read of the body, a read operation, a `plan`, and the wait on a key another request holds. A write, or a `commit`, that
  was entered runs to its end and finishes its key, so a repeat finds its answer. The run of an operation with a stream
  output is not interrupted either: it goes on without its reader, and what it still emits is dropped. To cut a write
  short, bound it in its handler (`Effect.timeout`).
- **A resource with an end** (a pooled transaction, a layer with a finalizer) that you provide around the handler is
  released when the `Response` is made. An answer that is no stream is complete by then, and so is a write whose caller
  left. The run behind a stream is not: it still emits, and goes on when its reader left. For an operation with a stream
  output, provide what lives as long as the server, such as the pool, and open the resource inside the handler, which
  then holds it until the run ends:

  ```ts
  ({ call }) =>
    Effect.gen(function* () {
      const pool = yield* Pool;
      const connection = yield* pool.connect; // released when this scope closes, after the last event
      for (const row of yield* connection.rows) yield* call.emit(row);
      return { done: true };
    }).pipe(Effect.scoped);
  ```

## A TypeScript client for a server

`atip-client generate` writes one TypeScript file with a typed function for each operation of an atip/2 server. It reads
what the server serves over HTTP, `openapi.json` and the operation documents, so the server may be written in any
language.

```sh
bunx atip-client generate https://api.example.com/api/v1 --out src/acme.client.ts
bunx atip-client generate https://api.example.com/api/v1 --out src/acme.client.ts --check  # in CI
```

`--check` writes nothing and exits 1 with `CLIENT_FAILED` when the file differs, naming the operations. When CI cannot
reach the server, save the catalog with `atip-client pull <url> --out acme.catalog.json` and give that file as the source.
`--credential-env ACME_AUTHORIZATION` names the environment variable that holds the `Authorization` value of a server
that asks for one. Leave the generated file out of your formatter: `--check` compares bytes.

```ts
import { createClient } from "./acme.client.ts";

const client = createClient({
  baseUrl: "https://api.example.com/api", // the address before /v1
  headers: async () => ({ authorization: `Bearer ${await token()}` }), // called before each request
  onFailure: (operation, error) => log.warn(operation, error.code), // sees each failed answer once
});

const found = await client.members.get({ id: "7" });
if (found.ok) show(found.data);
else
  switch (found.error.code) {
    case "MEMBER_NOT_FOUND":
      return suggest(found.error.hint);
    case "network":
      return found.error.retryable ? later() : ask();
    default:
      return report(found.error.message);
  }
```

- **Names.** The operation id with each kebab-case word in camel case: `work-items.get` is `client.workItems.get`. The
  arguments are one object with the names of the input document, and the client puts each into the path, the query string,
  a header or the body (ATIP-0037 3). An argument that may be left out also takes `undefined`, at any depth, and is then
  not sent. Answer types stay exact: a member they may lack is never `undefined`.
- **Failures.** A call never rejects. `error.code` is a code of the operation or a core code, in capitals, or one of the
  client's own, in small letters:

  | `code`      | When                                                                                  | `refused` |
  | ----------- | ------------------------------------------------------------------------------------- | --------- |
  | `unlisted`  | the server answered a code the operation does not list; `answered` holds it           | as sent   |
  | `unsent`    | nothing was sent: an `id` that cannot travel in a path, a malformed key               | `true`    |
  | `network`   | `fetch` failed; the thrown value is in `cause`                                        | `false`   |
  | `aborted`   | the caller's `signal` ended the call                                                  | `false`   |
  | `foreign`   | no atip/2 envelope (a proxy's page), or a `schemaVersion` major it cannot read        | `false`   |
  | `cut`       | a stream stopped before its `end`                                                     | `false`   |
  | `malformed` | the data has another shape ([Checked answers](#checked-answers)); `member` says where | `false`   |

  `refused: false` means the client cannot know whether something changed. `retryable` is `true` only where a repeat is
  safe: a read, a `replay-safe` operation, or a call with an `idempotencyKey`. The client sends each call once and never
  repeats it.

- **Keys and previews.** `idempotencyKey` is an argument; the client never makes one. A destructive operation answers its
  plan, and the type takes `commit: true` only together with `planDigest`.
- **Unknown kinds.** In answer types, a union selected by a member such as `kind` has one more arm: that member alone,
  typed `Unlisted`, a string that equals none of the known values. A newer server may send such a kind. `switch` and `===`
  narrow the known arms as before; an exhaustiveness check compiles only once it handles the new one. A member that every
  known arm has is read after narrowing, since nothing promises it on an unknown kind. A `Record` keyed by the member asks
  for a key of `Unlisted` too: key it by `Exclude<Kind, Unlisted>` and narrow before the lookup. Input types stay closed.
- **Pages.** `for await (const page of pages(client.members.list, { team }))`, with `pages` from `@monotide/atip/client`,
  yields one answer for each page and ends after the last one or the first failure.
- **Streams.** A stream operation answers `events` to iterate over and `end()`, which answers how it ended. Leaving the loop
  cancels the request.

  ```ts
  const build = await client.build({ verbose: 2 });
  if (build.ok) {
    for await (const event of build.events) show(event.data);
    const end = await build.end();
  }
  ```

- **Other runtimes.** The client runs in browsers, Node, Bun and on a Lynx background thread. Pass `fetch` to set your own
  rules, such as a deadline or a fixed origin. On Lynx a stream's events arrive together at its end, unless the page
  or your `fetch` turns on Lynx's streaming.

Without decoders the client does not check the data against its schema ([Checked answers](#checked-answers) has how to ask
for that). It imports neither `effect` nor `zod` either way. In an app on Effect, keep one wrapper for all calls:

```ts
import type { Answer, CallOptions } from "@monotide/atip/client";
import { Effect } from "effect";

const call = <Data, Code extends string>(
  send: (options: CallOptions) => Promise<Answer<Data, Code>>,
) =>
  Effect.promise((signal) => send({ signal })).pipe(
    Effect.flatMap((a) => (a.ok ? Effect.succeed(a.data) : Effect.fail(a.error))),
  );

call((options) => client.members.get({ id: "7" }, options));
```

When the server is in the same repository, a script reads the catalog from its handler without a network:

```ts
import { clientSource, readCatalog } from "@monotide/atip/generate";

const handler = toWebHandler(fetchHandler(acme, { base: "/api" }));
const catalog = await readCatalog({
  url: "http://localhost/api/v1",
  fetch: handler,
});
await writeFile("src/acme.client.ts", clientSource(catalog));
```

### Checked answers

`--decoders` writes a second file, of Effect schemas, that exports one value, `decode`. Pass it to the client, and the
data of every answer is checked:

```sh
bunx atip-client generate https://api.example.com/api/v1 --out src/acme.client.ts --decoders src/acme.decoders.ts
```

```ts
import { createClient } from "./acme.client.ts";
import { decode } from "./acme.decoders.ts";

const client = createClient({ baseUrl: "https://api.example.com/api", decode });

const found = await client.members.get({ id: "7" });
if (!found.ok && found.error.code === "malformed")
  log.error(found.error.operation, found.error.member);
```

- **What is checked.** The `data` of a success, of each stream event and of a stream's successful end, for every operation.
  The `data` and `error` of a failure are not, nor are the arguments of a request, which the types hold and the server
  enforces. An operation that the decoders do not know fails too, so generate both files together; `--check` with
  `--decoders` compares both.
- **What fails.** A required member that is missing, or a value of another JSON type. What a newer server adds passes and is
  kept: an object member, an enum value, a union kind. A broken `pattern` or `format`, or a number out of its bounds,
  passes. The call answers the data as it was parsed.
- **The failure.** `error.code` is `malformed`. `member` is a JSON Pointer to the first mismatch, such as
  `/data/items/3/title`, and `message` says what type was expected and found, never the value. `refused` is `false`: the
  server answered success and may have changed something. A stream yields no event from the first that fails on, cancels
  the request, and `end()` answers the failure.
- **What it costs.** The file imports `effect`, and the schemas of all operations are in the bundle. They are built once,
  when the file loads, and no code is built at run time. Without `decode` the bundle holds no schema.
- **On a phone engine.** Effect uses `TextEncoder` and `TextDecoder` when it loads. An engine without them, such as
  PrimJS, needs a polyfill of both installed before the decoders are imported. No answer is checked with them. The client
  without `decode` needs neither.

A schema that cannot be printed as a decoder is refused with `CATALOG_INVALID` and the name of the operation. A script writes the file with `decoderSource(catalog)` from `@monotide/atip/generate`.

## Wire shapes and `@monotide/atip/validate`

`Wire` holds an Effect Schema for every normative wire contract in `schema/`: `envelope`, `success`, `failure`, `meta`,
`work`, `page`, `truncated`, `warning`, `error`, `detail`, `hint`, `step`, `registryEntry`, `reasonEntry`,
`warningEntry`, `schemaAnswer`, `catalogData`, `tree`, `treeEntry`, `collection`, `collectionSummary`, `operation`,
`argument`, `output`, `schemas`, `errors`, `batchReport`, `batchItem`, `streamLine`, `start`, `event`, `end`, `guide`
and `cliInput`.

To check a document, call `wireProblems(schema, value)`. It returns an empty array when `value` conforms, or
`"<RFC 6901 pointer> <message>"` strings when it does not (the pointer of the whole document is written `/`). To get the
typed document, decode with Effect Schema:

```ts
import { Schema } from "effect";
import { Wire, wireProblems } from "@monotide/atip";

const value: unknown = JSON.parse(line);

const problems = wireProblems(Wire.envelope, value); // [] when it conforms

const decode = Schema.decodeUnknownResult(Wire.envelope, { onExcessProperty: "error" });
const result = decode(value); // a Result: the typed envelope, or the error
```

Always pass `onExcessProperty: "error"` when you decode; `wireProblems` passes it for you. Without it, a closed object
drops a member it does not name instead of refusing it, and a `oneOf` may then match two branches.

The document types, such as `Envelope`, `Meta` and `CliInput`, are derived from `Wire`. Their members and arrays are
readonly: copy a document before you change it, and type a list as `ReadonlyArray`.

For test suites, `@monotide/atip/validate` exports pre-bound validators:

```ts
import {
  batchReportProblems,
  envelopeProblems,
  guideProblems,
  registryEntryProblems,
  schemaAnswerProblems,
  streamLineProblems,
  warningEntryProblems,
} from "@monotide/atip/validate";
```

## Design and versions

The architecture and design trade-offs are documented in
[approaches/typescript.md](https://github.com/journeyWorker/atip/blob/main/approaches/typescript.md). Releases are
tagged `atip-ts-vX.Y.Z` and versioned independently of the specification and the Rust crates. `CONTRACT` is `"atip/2"`
and `CONTRACT_VERSION` is `"2.0"`.

## License

MIT
