# TypeScript, Effect 4, zod and Effect Schema: one core across CLI, HTTP and MCP

Not normative. How `@monotide/atip` 0.12.0 (`packages/atip`) implements `atip/2` (contract version `2.0`) for
TypeScript tools built on Effect 4, with operation schemas in zod 4 or Effect Schema. Normative rules live in
`spec/core.md` (`core`), `spec/binding-cli.md` (`binding-cli`), `spec/binding-http.md` (`binding-http`),
`spec/binding-mcp.md` (`binding-mcp`), and the numbered specifications of `spec/`, among them `spec/ATIP-0020-argument-domains.md`
(ATIP-0020), `spec/ATIP-0030-field-selection.md` (ATIP-0030) and `spec/ATIP-0031-query-profile.md` (ATIP-0031). Tools that implement `atip/1` stay on
`@monotide/atip` 0.1.

## 1. Why one schema object is the single source of an operation's input

A tool that writes its catalog by hand and parses inputs separately states every argument twice: once in the published
description (`valueType`, `required`, `default`, `domain`, CLI flags) and once in the decoder or handler. Whenever one
side drifts, callers that trust `schema` construct requests the handler refuses, or the handler accepts values the
published schema says are invalid.

In `@monotide/atip` 0.12.0, each operation is declared once with `defineOperation(spec, handler)`. Its `input` is a zod
object (`z.object`) or an Effect Schema struct (`Schema.Struct`), one member per named argument (`ATIP-0019 1.1`); its
outputs are zod schemas, Effect schemas or JSON Schemas as they stand ([D51](../decisions/D51-schema-libraries.md)). The
wire shapes of the package itself (`Wire`) are declared in Effect Schema in `src/wire/`, and the files of `schema/` are
generated from them ([D68](../decisions/D68-schemas-from-declarations.md)). Effect 4 is also used where
execution needs typed error channels and effects: a handler returns
`Effect.Effect<D | Answer<D>, FailureOf<E> | CoreFailure, R>`, `R` the services of the host it needs, so failing with an error code absent from `errors` (other
than a core code in `CoreErrors`) is a compile-time type error (`test/define-types.test.ts`). The handler is
given one object, `{ call, input }` ([D72](../decisions/D72-one-argument.md)). `input` has the input's decoded type
(zod's output type, Effect's `Type`); the data the handler answers is what the published output schema describes and
goes on the wire as it is (zod's output type, Effect's `Encoded`).

### 1.1 One schema path, two thin adapters

Both libraries reach the package through the same two standards: Standard Schema for decoding and draft 2020-12 JSON
Schema for publishing. A `SchemaAdapter` (`src/schema-adapter.ts`) is all a library supplies:

| Member | zod (`src/zod.ts`) | Effect Schema (`src/effect.ts`) |
|---|---|---|
| `decode` | `schema["~standard"].validate` | `Schema.toStandardSchemaV1(schema)["~standard"].validate` |
| `jsonSchema` | `z.toJSONSchema` (`io: "input"` for an argument, `"output"` for an output) | `Schema.toJsonSchemaDocument` (`onExcessProperty: "error"`), with each annotated check's `allOf` member merged into its node |
| `fields`, `objectOf` | `z.object` shape | `Schema.Struct` fields |
| `metadata` | none: zod's JSON Schema carries `.meta()` | `SchemaAST.resolve`: the annotations Effect leaves out of JSON Schema (after `withDecodingDefaultKey`) |
| `unpublished` | a `.refine()` check | a filter without a JSON Schema, or one whose JSON Schema drops it (`[{}, true]`, as `isPattern` without the `u` flag) |

Everything else is one library-neutral path in `src/schemas.ts`, so a zod tool and an Effect tool that say the same
thing publish the same catalog.

### 1.2 Deriving the catalog argument object

`argumentEntries(input, operation)` derives each member of the input with the member's adapter:

1. **Metadata.** `help`, `cli`, `defaultNote` and the package's tag (`x-atip`) come from the member's JSON Schema and
   the adapter's `metadata`. zod writes them with `.meta({ ... })` or `.describe(...)`, Effect with
   `.annotate({ ... })`; `src/effect.ts` adds `cli` and `defaultNote` to Effect's annotation types.
2. **Required, optional and the default.** The package decodes `{}` against a one-member object: a failure makes the
   argument `required`, a success without the member makes it optional, and a success with it gives its `default`. The
   rule needs no knowledge of either library's wrappers (`.optional()`, `.default()`, `Schema.optionalKey`,
   `Schema.withDecodingDefaultKey`). It decodes twice and refuses a default that differs between the two (a default
   computed at each decoding, such as a fresh id), and it refuses a default that is no JSON value or fails the
   argument's own `Input` property (a default transformed off the wire type, such as `.default("42").transform(Number)`).
   A catalog states one default a caller could send; a computed one is an optional argument with a `defaultNote`.
3. **Value type and domain from JSON Schema.** A JSON Schema `array` makes the argument repeatable, and its `items`
   carry the value; a keyword on the list itself (`maxItems`, `uniqueItems`) is refused, since no domain states how many
   values a repeatable argument takes. Inside a `json` argument, `minItems` and `maxItems` stay in the domain (2.1).
   - `type: "string"` with `enum` becomes `valueType: "enum"` and `possibleValues: [...]` (`z.enum`, `Schema.Literals`).
   - `type: "boolean" | "number" | "string"` becomes that `valueType` (with `"string"` omitted in the catalog document
     because it is the default, `ATIP-0019 5.1`).
   - `type: "integer"` (`z.int()`, `Schema.Int`) becomes `valueType: "integer"`. The safe-integer bounds
     (`±9007199254740991`) both libraries write are stripped from `domain`, because `atip/2` implies them for every
     integer (ATIP-0019 2).
   - Any other JSON Schema is no argument: a union (`Schema.optional`, which admits `undefined`, and `Schema.Number`,
     which admits the non-finite numbers, are unions; use `Schema.optionalKey` and `Schema.Finite`) or JSON (use
     `jsonArgument`).
   - Remaining JSON Schema keywords (`minimum`, `maximum`, `exclusiveMinimum`, `exclusiveMaximum`, `multipleOf`,
     `minLength`, `maxLength`, `pattern`, `format`) become the argument's `domain`, in one keyword order whatever the
     library wrote, and must keep to the profile of ATIP-0020 (`src/domain.ts`): the keywords of the value type (ATIP-0020 2), a
     pattern in the I-Regexp form (ATIP-0020 3), safe integer bounds (ATIP-0019 2).
4. **Tags for value types and sharing.** Each library's helpers put an `x-atip` tag in the schema's metadata:
   - `pathArgument()` tags a string as `valueType: "path"`.
   - `jsonArgument(domain)` tags a non-null JSON schema with `valueType: "json"` and its catalog `domain` object.
  - `jsonArgument(schema)` tags a schema of the library itself with `valueType: "json"` and no domain. The domain is then
    the schema's published wire form, with every `$ref` replaced by its definition (a recursive schema is refused, ATIP-0020
    2 has no reference) and what restricts nothing left out (`examples`, `default`, `x-` keys, a `propertyNames` that only
    says the keys are strings). The handler gets the decoded value: zod decodes its input form, and the Effect adapter
    decodes through `Schema.toCodecJson`, the codec `toJsonSchemaDocument` publishes.
   - `sharedArgument(name, schema)` tags an argument shared across operations (`ATIP-0022 3.1`): the operation document
     lists `"name"` as a string reference, and `buildCatalog` lifts the derived argument object into `tree.arguments`.
     An operation that uses it otherwise (optional where the others require it) is refused, naming the operation.
  - `reserved.<name>` tags one of the fixed-shape reserved arguments (`id`, `parent`, `where`, `sort`, `include`,
    `commit`, `planDigest`, `limit`, `cursor`, `all`, `dryRun`, `idempotencyKey`, `wait`, `timeout`, `ATIP-0019 4.1`),
    which the operation document also lists by string name. If an operation needs a custom default or help text on a
    reserved name (for example `limit` with a default
     of 50 or `timeout` with `"10m"`), it declares a regular field under that name; `argumentEntries` verifies that its
     derived `valueType` still matches the reserved definition.
5. **CLI metadata in `cli`.** Command-line facts (`position`, `variadic`, `short`, `valueName`, `env`, `commaList`,
   `count`, `ATIP-0033 3`) live in the `cli` metadata key. `cliWithoutDefaults` strips default values
   (`variadic: false`, `commaList: false`, `count: false`, and `valueName` when equal to the argument's `UPPER_SNAKE`
   name) before emitting the CLI catalog (`ATIP-0033 5.2` rule 4).

An argument check its JSON Schema leaves out is refused: a zod `.refine()` anywhere, including before a `.transform()`,
a check after a `.transform()` or on the `out` side of a `.pipe()`, an Effect filter without a JSON Schema, a pattern
without the `u` flag, and an Effect filter on the decoded side of a transformation (`Schema.NumberFromString.check(...)`;
Effect publishes the encoded side). A domain states every restriction of the argument's value (ATIP-0020), so such a
check is a validator (`ATIP-0023 1.1`). One looser fragment is accepted: a length bound counts UTF-16 code units in
JavaScript and code points in JSON Schema, in both libraries.

The same walk goes through every member of an argument's schema, since JSON Schema says nothing of some of them: zod
publishes `z.date()` as `{}`, as it does `z.unknown()`, so a schema with no JSON form on the wire side is read from the
schema itself, and so is a pattern's flag `i`, `m` or `s`, which JSON Schema cannot state. A library's `\d` and `(?:` are
rewritten to `[0-9]` and `(`, the profile's spellings with the same meaning; a hand-written domain is not rewritten. The
profile of ATIP-0020 then applies at every depth of a domain.

### 1.3 Publishing output schemas

`outputJson` (`src/schemas.ts`) publishes an output schema through its adapter, or as it stands for a JSON Schema. The
named schemas (zod's `$defs`, Effect's schemas with an `identifier` annotation) go to the operation's `schemas` under
`#/schemas/<Name>`. Every published schema, the operation's own `schemas` included, must keep to the JSON Schema subset
of ATIP-0022 7 rule 17 (no `if`/`then`/`else`, `unevaluated*`, `dependentRequired`, `dependentSchemas` or
`dependencies`); `defineTool` refuses one that does not, naming the operation and the schema.

The two libraries write the same output in different words: Effect states the safe-integer bounds of `Schema.Int`,
writes `Schema.Literals` as a typed `enum` and a union of objects as `anyOf`, and has no `not`. `test/catalog.test.ts`
lists each such difference between the zod and the Effect Schema `acme`.

### 1.4 Deriving `Input` and running step 2 validation

In `atip/2`, an operation's `Input` JSON Schema in `schema` (`schemas: true`) and in HTTP `openapi.json` is a
mechanical function of its full argument set (`ATIP-0019 3.1`). `deriveInput(args, query)` (`src/input.ts`)
builds that exact draft 2020-12 object schema (`type: "object"`, `additionalProperties: false`, `properties`,
`required`) from the catalog argument objects, including shared arguments, reserved arguments, the `fields` argument
implied when an output declares field selection, `$ref`s to `#/schemas/Where` and `#/schemas/Include` (ATIP-0031 6 and ATIP-0032 3), and
`limit.maximum` from the collection's `query.limits.maxLimit`.

At request time, `validate` (`src/core.ts`) executes steps 2 and 3 of `ATIP-0024 1.1` in order:

1. **Step 2 (input document against `query.limits`, `id`/`parent`, the query profile, `maxLimit` and `Input`).** It
   checks that the input is a JSON object, then checks its classes in the fixed order of ATIP-0024 1.1` step 2 (`src/query.ts`,
   `src/core.ts`): (a) `query.limits` on `where` and `include`; (b) the pattern, dot-segment and R2 rules on `id`, then
   `parent`; (c) the query profile on `where`, `sort`, then `include`; (d) `maxLimit` on `limit`, then on each
   relation's `limit` in declared order; (e) the `Input` schema: every missing required argument (`MISSING_ARGUMENT`),
   every unknown key (`UNKNOWN_ARGUMENT`, with `expected` and a `schema` hint), and every type or domain violation
   (`INVALID_VALUE`, checked by `checkValue` in `src/schema-check.ts` against the derived property schema). When an
   input has two or more class-(e) problems, all of them are returned together in `error.details` (`ATIP-0002 1.1`).
2. **Step 3 (constraints, decoding, validators, field paths).**
   - Stateless constraints (`atLeastOne`, `exactlyOne`, `atMostOne`, `requires`, `forbids`, plus the implied mutual
     `requires` between `commit` and `planDigest`) are checked against the explicitly given arguments (excluding arguments
     filled from `cli.env`, and counting an argument at its default as absent).
   - `decodeInput` decodes the document through the input's Standard Schema to fill defaults and produce the typed
     `values` object for the handler.
   - Each declared validator (`spec.validators`) runs against `values` and refuses with its declared error code and
     reason when `check(values)` returns a problem.
   - If the operation's report output declares `fields`, any requested `fields` paths (including paths into declared
     `query.relations`, ATIP-0032 2) are checked with `selectable` and `relationSelectable` (`src/fields.ts`, `src/query.ts`,
     ATIP-0030 3) before the handler runs.

## 2. One transport-free core with thin adapters

`atip/2` separates the protocol core from transport framing (`core 1.2`). In the package, `defineTool` builds the CLI
catalog once, projects the HTTP and MCP catalogs from it, and exposes one transport-free `handle(core, catalog, request,
context)` function (`src/core.ts`).

```
defineCollection(...) / defineOperation(...) ──► buildCatalog(spec) ──► projectCatalog(cli, binding, stdio)
                                                        │                        │
                                                        ▼                        ├──► schema / skills.list / skills.get
                                                   Core (handle)                 ├──► openApi(httpCatalog)
                                                        ▲                        └──► toolsList() (three effect tools)
                                  ┌─────────────────────┼─────────────────────┐
                                  │                     │                     │
                               runCli             fetchHandler           mcpHandler
                            (src/cli.ts)          (src/http.ts)         (src/mcp.ts)
```

### 2.1 Catalog projection across bindings

`buildCatalog` constructs the full CLI catalog (`binding: "cli"`). `projectCatalog(cli, binding, stdio)`
(`src/catalog.ts`) derives the HTTP and MCP catalogs by applying the projection rules of `ATIP-0025 2.1`:

- Every argument's `cli` member is stripped (both in `operation.arguments` and in `tree.arguments`).
- Batch outputs (`batch: true`), `input.batch`, `input.maxItems`, and `artifact` outputs are removed, and `schemas`
  retains only `Input` and the output schemas reachable from the remaining outputs.
- Any operation that takes an argument with `valueType: "path"` is omitted unless the caller shares the local file
  system (`binding === "cli"` or `binding === "mcp"` with `stdio: true`). Collections that lose all of their operations
  and have no remaining child collection are removed from `tree.collections` and `collections`.

From the projected catalog, `openApi` (`src/openapi.ts`) derives the OpenAPI 3.2.1 document (`ATIP-0052 1`),
where `relaxSchemas` (`src/fields.ts`) drops `required` from object cut nodes at and below `fields.records` so projected
responses validate against the published output schema (ATIP-0030 5). MCP's `tools/list` is the tools `read`, `write` and `destructive` that have
an operation (`toolsList(catalog)`), with an `{operation, arguments}` input schema (`operation` an `enum` of the ids of the
tool's effect, carrying `"x-mcp-header": "Operation"`), the envelope as output schema and annotations by effect. Over
MCP, and on every binding of a tool with `groups`, `schema` without arguments answers the tree without the entries of collections' operations, with a step in
`meta.next` to the first collection (ATIP-0022 3.1); the tree of `tool.catalog(binding)`, which `tools/list`, `search` and
refusals are made from, stays whole.

A tool that writes its OpenAPI document itself, rather than serving `openApi`'s, passes it through `bundleContract(document)`
(`src/bundle.ts`): the returned copy names every schema of the contract it refers to by the component
`atip.<file>.<def>`, with those components in the typed profile, as `openApi` derives them (`ATIP-0052 1.1` item 5).

### 2.2 What the three adapters do

Each adapter translates between its wire transport and `tool.handle(binding, { operation, arguments }, context)`:

- **CLI (`runCli` in `src/cli.ts`).** Resolves leading command words to an operation or collection id (`members get` →
  `members.get`, with `id` as positional operand 0 on item operations), handles `--help`/`-h` and `--version`/`-V`
  (refusing them in `--json` mode with a hint pointing to `schema`, `ATIP-0035 1.2`), parses flags and positional
  operands (`ATIP-0033 2`), reads `--input` from inline JSON, a file or `-` (stdin, refused when `stdinIsTty` is
  true), refuses control arguments inside `--input` documents (`CONTROL_IN_DOCUMENT`, `ATIP-0034 3.1`), checks for
  conflicts between argv and `--input` (`INPUT_CONFLICT`), fills absent arguments from `cli.env` (recording them in
  `context.filled` so constraints only test caller-supplied arguments), and calls `tool.handle("cli", ...)` or
  `tool.handleBatch(...)`. It maps `ok` and `error.refused` to exit codes `0`, `1` and `2` (`ATIP-0011 1.1`).
- **HTTP (`fetchHandler` in `src/http.ts`).** Serves `GET /.well-known/api-catalog` (RFC 9727 linkset to
  `{base}/{surface}/openapi.json`), `GET {base}/{surface}/openapi.json`, and `GET {base}/{surface}/schema/errors/{CODE}`.
  For operation routes under `{base}/{surface}`, it processes requests in the order of ATIP-0038 1 (Table T10):
  checks the credential through the optional `authenticate` hook (returning HTTP 401 with `AUTHENTICATION_REQUIRED` and
  `WWW-Authenticate` on an invalid credential, and before route resolution or method checking for a missing caller on a
  closed route), resolves the route from `{collection}.{verb}` (`GET`, `HEAD`, `QUERY`, `POST`, `PATCH`, `DELETE`, and
  `204` on `OPTIONS` with `Allow`, `Accept-Query` and `Link: rel="service-desc"`), checks `Content-Type: application/json`
  on non-empty bodies, reads the six control arguments from the URL query string and `idempotencyKey` from the
  `Idempotency-Key` Structured Field String header, checks `input.maxBytes` before JSON parsing (HTTP 413 with
  `Connection: close`), reassembles the input document from the path (`id`, `parent`), query string, header and JSON
  body, and passes `{ operation, arguments }` to `tool.handle("http", ...)`. Success envelopes return `application/json`
  with HTTP 200, 201 with `Location` on a non-dry-run `create`, or 202 with `Location` when an `async` operation accepts
  work; failures return `application/problem+json` (RFC 9457 `type`, `title`, `status`, `detail` around the envelope)
  with the status of ATIP-0014 Table T3 (`failureStatus` in `src/openapi.ts`, and `Retry-After` when `error.retryAfter` is set).
  Discovery answers carry `Cache-Control` with `max-age` and an `ETag` (answering `304 Not Modified` on `If-None-Match`);
  every other answer carries `Cache-Control: no-store`. Streams return `200 OK` with `Content-Type: text/event-stream`.
- **MCP (`mcpHandler` in `src/mcp.ts`).** Speaks JSON-RPC 2.0 in MCP `2026-07-28` alone: every request carries the
  protocol version and the client's capabilities in `_meta` (`-32602` without them, `-32022` for another version), and
  it answers `server/discover` (with `instructions` naming `read` with `{"operation": "schema"}` and, at L2,
  `{"operation": "skills.list"}` and `{"operation": "skills.get"}`), `tools/list` and `tools/call`, each result with
  `resultType: "complete"`, plus at L2 the Skills extension (`skills/list`, `skills/get`, `resources/list`,
  `resources/templates/list`, `resources/read`) and, when an operation declares `async`, the Tasks extension
  (`CreateTaskResult` with `resultType: "task"`, `tasks/get`, `tasks/cancel`, `subscriptions/listen`). There are three
  MCP tools, named by effect: `read`, `write` and `destructive`, each taking `{operation, arguments}`. A call is resolved
  in the order of `ATIP-0039 1.1`: an unknown tool name is JSON-RPC error `-32602` with an `OPERATION_NOT_FOUND`
  envelope as `data` (`expected` the three tool names); a missing or non-string `operation` is `INPUT_INVALID`
  (`MISSING_ARGUMENT` or `INVALID_VALUE`, `field` `/operation`); an operation id the catalog lacks, or a collection
  without a verb, is the ordinary `OPERATION_NOT_FOUND` or `OPERATION_REQUIRED` envelope; an operation called through
  the tool of another effect is refused with `INPUT_INVALID`, reason `WRONG_TOOL`, `field` `/operation`, and a hint that
  is the step of the operation without arguments (they were not read, and none is repeated), so its rendering goes
  through the right tool. Operations run through `tool.handle("mcp", ...)` and
  return the envelope in both `result.structuredContent` and `result.content[0].text`, with
  `isError: envelope.ok !== true`. `renderMcpStep(catalog, step)` renders a step into that call.

### 2.3 Authorization, request members, observation and the bound of a body

A deployment that asks an authorization service about every request (the caller, the operation, the
resource) needs that question asked in one place that no binding and no operation can skip. `defineTool({ authorize })` is
that place. `handle` calls it after the input document passed validation (ATIP-0038 Table T10 step 11, ATIP-0024 1.1
steps 2-3) and before any code of the operation: before the `context` resolver, before an idempotency key is reserved, before
a handler, a stream or accepted work starts. It is given `{ operation, binding, caller?, request, arguments }`: the
`ContextRequest` plus `arguments`, the validated document with its defaults, which is what the handler would receive.
`handleBatch` asks it for every item, in order, before any item runs, as it validates every item before any runs, so a
refused item leaves nothing written and the failure names the item (`field` `/<index>`). `runCli`, `fetchHandler` and
`mcpHandler` all go through `handle` and `handleBatch`, and so does a monitor called by accepted work.

It is an Effect that succeeds to proceed, or fails with a `ToolFailure` of a code in the tool's registry (`Denied.fail({ message })` of a
defined error the operations list in `errors`). A refusal is an operation-level failure (ATIP-0002), after validation:
its envelope, HTTP status (ATIP-0014 Table T3: a `DENIED` code is `403`), MCP result and CLI exit (`2` for a refusal) are
those of a handler that refused before any effect. The spec needs no change: the order of ATIP-0038 and the failure model
of ATIP-0002 already hold it.

Nothing but a success without a value proceeds. A defect of `authorize` is `INTERNAL` (as for a handler that throws; `500`, exit
`1`); so is no answer within `authorizeTimeout` ms (optional; when set, a slower `authorize` is interrupted and nothing
runs), a value, a failure that is no `ToolFailure`, and one of a code in no registry. `INTERNAL` is the one core code for this: ATIP-0002 4.1 has no core
`UNAVAILABLE`, only the condition, which a tool names itself (`AUTHZ_UNAVAILABLE`). A tool that wants a `503` when its
authorization service is unreachable catches that error in `authorize` and fails with its own `*_UNAVAILABLE` failure; the
core's `INTERNAL` is the net under it, never a way through. The discovery builtins `schema`, `skills.list` and
`skills.get` are not passed to `authorize` unless `authorizeDiscovery: true`. `tool.authorizes` says whether the tool has
an `authorize`, so a host can refuse to start without one. `authorizeTimeout` and `authorizeDiscovery` without `authorize`
are refused by `defineTool`.

No thrown text reaches the caller. Every `INTERNAL` answer for a throw of a handler, a `context` resolver, `authorize` or
`authenticate` says only `an unexpected defect`, in `error.message` and in the problem's `detail`: what was thrown may hold a
host name, a credential or a query (`connect ECONNREFUSED policy-db.internal:5432 password=...`). The thrown value goes to
`RequestContext.defect` and so to `observe`'s `error`, where the host logs it.

A failure of the handler, the `context` resolver, `plan`, `commit` or a reconciler
is judged by its code against the operation's CLI catalog: its `errors`, the validator, constraint and reconciliation
codes, and the core codes ATIP-0022 5.2 implies for every operation or for a feature of this one. The CLI catalog is read
on every binding, because the others drop `input.batch`. Any other code, and a returned `INTERNAL`, is answered as a
throw is; the hook receives an `UndeclaredFailure` (`operation`, `code`, `cause`, `requestId`), and without a hook its
message is one line on stderr. `authorize` and `authenticate` are tool-wide policy and are not judged.

`fetchHandler({ requestMeta, observe })` takes two hooks. `requestMeta(request)` answers `x-` members that the handler adds to the
`meta` of every envelope and problem of that request, a stream's `end` result included (`meta` allows the extension
members `^x-[a-z][a-z0-9-]*$`, ATIP-0001 1.5): `x-request-id` from a header, say. A function's keys cannot be checked when
the handler is defined, so a key outside the pattern, or a throw, answers that request `500` `INTERNAL` without the members and
is observed. `observe(event)` is called once per request when its response is built (when the stream ended, for a stream),
with `{ request, operation?, status, code?, error? }`: the access log. `operation` is there once the route and method select
one, `code` is the `error.code` of a failure envelope, and `error` is the first value a handler, `context` resolver,
`authorize`, `authenticate` or `requestMeta` threw, which the answer reduces to `INTERNAL`: the defect log. `observe`
cannot change the response. A defect of `observe` is not swallowed silently and does not go on (it would lose the
response the caller is owed): it is written to `console.error` and the response goes out. A defect of `authenticate` is
answered `500` `INTERNAL` (ATIP-0038 1.2) and observed, not left to the host. A request whose caller left before it was
answered is observed with status `499`.

ATIP-0019 6.1 bounds every request body at L0; once a tool serves operation documents the bound
is the operation's `input.maxBytes` (ATIP-0022 5.1 requires it in every operation document). An operation that declares no
`maxBytes` has `65536`, applied by `buildCatalog`, and the discovery builtins `4096`; so no operation is unbounded and
the package has no separate tool-wide bound. `fetchHandler` refuses a declared `Content-Length` over it before reading, and
reads a body without one to at most the chunk that passes it (`413`, `INPUT_TOO_LARGE`, reason `TOO_MANY_BYTES`); the CLI
checks the `--input` source and `handle` the document's own size against the same value.

A body that never ends holds a request, a reader and a slot open as surely as one that is too large,
and a bound on bytes does not stop it. ATIP-0038 2.1 lets a server bound the time from the start of a request to the end of
its body, and `fetchHandler` does: `bodyTimeout` (ms, default `30000`, a positive finite number, refused at creation
otherwise) is counted from when the handler receives the request, so time spent in `authenticate` is spent (size it for the
slowest `authenticate` plus the slowest body accepted; an `authenticate` slower than `bodyTimeout` makes every request with a
body `408`), and ends at the last byte. The timer starts when the first byte of the body is waited for, as one timer for the request, so a request
without a body starts none, and every read of the body races it. When it wins, the reader is cancelled and the request is
answered `408` `INPUT_INVALID`, reason `BODY_TIMEOUT`, `field` `""`, `Connection: close`, at step 9, before step 10 and any code of
the operation; the checks of steps 6 to 8 that need no body (method, media type, query string) come first and keep their status, so a
stalled body behind a wrong `Content-Type` is `415`; `observe` sees status `408` and the code. The deadline is the handler's and the same for every operation:
lowering it for one operation is not part of this option. A body already read in full when the deadline passes is not refused
afterwards.

Not every failure to authenticate is the caller's: when the keys of the issuer or the
directory are down, answering `401` tells a caller with a good credential to fetch a new one, and treating the request as
one without a caller serves it as anonymous on an open route. ATIP-0038 1.4 gives that case its own answer at step 1: the
failure of a registered code whose condition is `UNAVAILABLE`, with that code's status (`503`, `Retry-After`), no
`meta.operation`, no `WWW-Authenticate`. The caller reads the failure's `message` as written, unlike a thrown defect, which is
reduced to a fixed message: the tool builds it without the cause (no host name or secret). In `fetchHandler`, `authenticate` fails with a `ToolFailure` (as
`authorize` does); `fetchHandler` accepts only a failure of such a code the tool registered, since a refusal of the
credential itself is `{ refused }` (`401`), and anything else is a defect (`500` `INTERNAL`, the fixed message, the value to
`observe`). `authenticate` is called for every request as before, and its answer applies to every route; `requestMeta` and
`observe` see the answer like any other.

### 2.4 One Effect for a request

What a host gives the package and what the package gives a host are Effects ([D74](../decisions/D74-effect-edges.md)).
`tool.handle`, the handler of `fetchHandler`, `McpHandler.handle` and `runCli` each answer an Effect that needs the
services `R` of the code they run. The package runs none of them: only `toWebHandler` and the command `atip-client` do.

- **Services and spans.** A hook runs in the fiber of its request, so what the host provides around the request reaches it,
  a span and a service of that one request included. No hook is told of the request by another way.
- **Typed failure.** `authorize` and `authenticate` fail with a `ToolFailure`, and a store with a `StoreFailure`, whose
  `cause` goes to the `defect` hook. A defect stays a defect at every edge.
- **Interruption.** The core runs a request uninterruptible and opens the places where stopping loses nothing: the hooks,
  the read of a body, a read operation, `plan`, `reconcile` and the wait on a held key. A handler or a `commit` that was
  entered with an effect to make runs to its end, and its key is settled, released or marked unknown in the same region. A
  key is therefore never left `in-flight` by a caller that left.

### 2.5 The client generator

`@monotide/atip/generate` and the command `atip-client` make a typed client from what a server serves
([D69](../decisions/D69-typescript-client.md), [D71](../decisions/D71-client-decoding.md)). Nothing in it reads a tool's
declarations, so a server in Rust gives the same client.

- **Reading (`src/generate/index.ts`).** `readCatalog` asks for `openapi.json`, then asks `schema` for the document of
  each operation it lists, four at a time. The document gives the error codes, which OpenAPI does not name (ATIP-0052);
  `impliedCodes` adds those of ATIP-0022 5.2. A read that OpenAPI lists under `get` and `query` is one operation.
- **Printing (`src/generate/print.ts`).** `printSchema` writes a JSON Schema as a type. A shape it does not know is
  refused by the operation's name and never printed as `Json`. A constraint that no type states, such as `pattern`, is left
  to the server. Operations, types and members are sorted, so the same catalog gives the same bytes.
- **The runtime (`src/client/`).** The generated file holds types and one row per operation: method, path, whether a repeat
  is safe, whether it streams, and its codes. `connect` turns the rows into functions. A request equals the one
  `renderHttpStep` renders for the same step. The runtime imports no schema library and never parses a URL.
- **Decoders (`src/generate/decoders.ts`).** `decoderSource` prints the answer schemas as Effect schemas, constants of the
  module, and exports one function, `decode`. A schema holds only what a mismatch is made of: the JSON types, the required
  members and, to pick an arm, the selector of a union. Enums and constants become their type, so what a newer server
  adds passes. The printed types give each union with a selector one arm more, typed `Unlisted`.
- **Checking.** `connect` asks `decode` about the data of a success, of each stream event and of a successful end, after
  the envelope is judged, and takes only its verdict: the caller gets the parsed answer. So the runtime knows no schema
  library.
- **The contract's own types.** `src/client/contract-types.ts` holds `Meta`, the hint and the error object.
  `scripts/client-types.ts` prints it from `src/contract-schemas.gen.ts` with the same printer. git ignores both files, and
  `bun run generate` writes them.

## 3. How protocol exchanges map onto handler results

Handlers return an `Effect` yielding either raw output `data` or `answer(data, extras)` (`Answer<D>`), or failing with a
`ToolFailure` created by `DefinedError.fail(details)`. The core constructs the envelope, `meta` fields, projections and
follow-up steps (`meta.next`) uniformly across all bindings.

### 3.1 Destructive operations: the `{ plan, commit }` two-halves design

A destructive operation (`effect: "destructive"`) takes a `DestructiveHandler<Input, D, F>` with two methods (`src/operation.ts`,
`src/core.ts`):

- `plan({ call, input })` computes the preview without changing state and returns `Plan<D>`: `{ data, effects, digest?,
  staleMessage? }`. Its type omits `committed`, `planDigest` and `effects` from `data` so the handler cannot set them
  inconsistently.
- `commit({ call, input, plan })` executes the previewed plan and returns the report data (without `committed` and
  `planDigest`).

In `execute` (`src/core/execute.ts`), the core always runs `plan` first, both on a preview request and on a
commit request:

1. From the returned `Plan`, it takes `plan.digest` (when a remote backend computed one) or computes
   `planDigest({ operation, arguments: inputs, effects: plan.effects, data: plan.data })`, where `inputs` is the
   preview's arguments without `idempotencyKey`, which determines no effect (`src/plan.ts`, `sha256:` plus lower-case hex
   SHA-256 of RFC 8785 JCS canonical JSON, implemented synchronously in pure TypeScript with no external crypto or I/O
   dependency).
2. If `values.commit !== true`, it returns a preview envelope: `data` has `{ ...plan.data, committed: false, planDigest:
   digest, effects: plan.effects }`, and `meta.next[0]` is the commit step `{ operation, arguments: { ...previewArgs,
   commit: true, planDigest: digest }, reason: "carry out exactly this plan" }` (`ATIP-0041 1.2`).
3. If `values.commit === true`, it compares `values.planDigest` against `digest`. On mismatch, `commit` is never called;
   the core refuses with `PLAN_STALE` (`field: "/planDigest"`, no `received`, a recovery `hint` and `meta.next[0]` set to a
   fresh preview step). On match, it runs `commit` with that plan and merges `{ ...plan.data, committed: true,
   ...result.data }`.

Because `commit` and `planDigest` are in the operation's `input`, `constraintFailure` automatically enforces their
mutual `requires` relation (`ATIP-0041 1.1`) before `execute` runs.

### 3.2 Paging and field selection

- **Paging (`ATIP-0028 1`).** A paged handler returns `answer(data, { page: { returned, nextCursor?, total? } })`. When
  `nextCursor` is present, `successEnvelope` appends `{ operation, arguments: { ...validated.echo, cursor: nextCursor },
  reason: "the next page" }` to `meta.next`. Using `validated.echo` (the caller's explicit arguments without filled
  defaults) keeps the step minimal and faithful to what the caller sent. If a handler detects that filter arguments
  changed across a cursor, it fails with `CoreErrors.CURSOR_INVALID.fail({ reason: "ARGUMENTS_CHANGED", field: "/cursor",
  ... })`.
- **Field selection (`ATIP-0030`, ATIP-0029 1, ATIP-0032 2).** When a report output declares `fields: { records, keep?, paths,
  default? }`, `validate` resolves the active path list (`document.fields ?? fields.default`) and the effective field
  selection of each included relation (`selectionPlan` in `src/fields.ts`), unions each with its `keep`, and stores the
  selection plan on `Validated`. After the handler succeeds, `successEnvelope` calls `project(data, records, plan)`
  (`src/fields.ts`), which walks to the RFC 6901 pointer `records`, builds a prefix trie of the parsed field steps
  (`parseFieldPath`), projects every record object and included relation (preserving array order and `null` cut nodes,
  ATIP-0030 4), and records `meta.fields`.

### 3.3 Accepted work and monitors

- **Start operation (`ATIP-0044 1.1`).** An operation with `async: { monitor, reason? }` must return `answer(data, { work: {
  id, createdAt, updatedAt } })` on success (returning no `work` is an `INTERNAL` failure). `successEnvelope` sets
  `meta.work` to `{ id, state: "working", createdAt, updatedAt }` and unshifts the monitor step `{ operation: monitor,
  arguments: { id, wait: true }, reason }` onto `meta.next`, where the monitor operation takes the reserved argument
  `id` (such as `deploys.get`).
- **Monitor operation (`ATIP-0044 1.2`).** When a monitor returns `answer(data, { work: { id, state, createdAt, updatedAt } })`
  with `state: "working"` and the request did not pass `wait: true`, `successEnvelope` unshifts the `wait: true` step
  onto `meta.next`. When a monitor fails with a `TIMEOUT` condition code (such as `DEPLOYMENT_TIMEOUT`) and includes
  `work` in its failure details, `operationFailure` adds `{ operation, arguments: validated.echo, reason: "wait again" }`
  to `meta.next` and preserves partial `data` and `meta.work` on the failure envelope.

### 3.4 Streams

An operation with a `stream` output receives `call.emit(event)`. `handle` (`src/core/handle.ts`) puts the lines
in a queue and waits for the first `call.emit` call or the end of the handler, whichever comes first:

- If the handler finishes without calling `call.emit` and its envelope is a refusal (`error.refused: true`), `handle`
  returns `{ kind: "envelope", envelope }` so the binding reports a normal refusal (HTTP 4xx/5xx, CLI exit 2) without
  starting a stream (`ATIP-0045 1.3`).
- Once `call.emit` is called, or the handler completes with a success or a non-refusal failure (`error.refused:
  false`) without emitting events, the queue pushes the `start` line (`type: "start"`, contract and tool metadata), each
  `{ type: "event", data }` line, and finally `{ type: "end", result: envelope }`.

### 3.5 CLI batches

`handleBatch` (`src/core.ts`, `ATIP-0047 2`) checks that the operation declares `input.batch: true` and a batch
output, verifies `1 <= items.length <= maxItems` (`INPUT_INVALID` with `EMPTY` or `INPUT_TOO_LARGE` with
`TOO_MANY_ITEMS`), and runs `validate` on every item first. Any step-2 or step-3 refusal on item $i$ prefixes pointers
with `/${i}` (`underItem`) and refuses the whole batch before item 0 executes. During execution, items run sequentially;
each success records `{ index, status: result.extras.unchanged ? "unchanged" : "written", data }`. The first runtime
failure records `{ index, status: "failed", error }`, marks all remaining items `{ index, status: "skipped" }`, and
returns a `BATCH_INCOMPLETE` failure envelope carrying `{ items }` in `data` and the batch output name in `meta.output`.

### 3.6 Idempotency store

`executeOnce` (`src/core.ts`, `ATIP-0043 1`) runs when the request carries a string `idempotencyKey` and the tool has an
`IdempotencyStore`. First, `resolveContext` runs the operation's `context` resolver (`ATIP-0001 1.6`, `4.4` step 4) to produce
`meta.context`. `executeOnce` then scopes the key to
`JSON.stringify([tool, operationId, context.caller ?? null, context.context === undefined ? null : sortedJson(context.context), key])`
(`ATIP-0043 1` step 1, `ATIP-0007 2.1`) and computes a fingerprint of the document sent, never of decoded values, where
two dates look alike: an absent argument gets its schema default when sending that default decodes to the same value,
`idempotencyKey` is removed, and the rest is written with its members in name order (`sortedJson`). When the handler gets
another value than that document, the text is the one element of a list, which no key of 0.6.0 is. Two texts that differ
only in an argument without a schema default being absent or empty (`false`, a count of `0`, `[]`) are one payload
(ATIP-0019 1.1). A store keeps one row per key, `{ scope, fingerprint, state: "in-flight" | "settled" | "unknown", answer? }`
(`IdempotencyRow`); a released key has no row.

- `store.reserve(scope, fingerprint)` atomically reserves the key (a new `in-flight` row) or returns
  `{ kind: "held", fingerprint, outcome }`, where `outcome` resolves once the row leaves `in-flight`. A different
  fingerprint is refused with `IDEMPOTENCY_KEY_CONFLICT`. With the same one, `executeOnce` waits for `outcome`: a
  settled key replays its answer, a released one is reserved anew and runs, and an unknown one is claimed: `claim`
  turns the row back to `in-flight` for exactly one caller, which reconciles; the others fail the claim, reserve
  again and wait on the claimer as on any key in flight.
- `execute` returns the answer with its finish, one of three: `settle` (a success, or a failure that ran), `release`
  (nothing happened: a refusal, `ATIP-0008 2`, or a defect in a destructive operation's `plan`, which makes no effect)
  and `unknown` (a defect or an undeclared failure after the package entered the code that makes the effect, the handler or
  a destructive operation's `commit`). `run` wraps that code in `Effect.suspend`, so a throw while it builds its effect is a defect
  too. An unknown run answers `INTERNAL`, and its key is marked unknown. A repeat claims it and reconciles, or, without
  a `reconciliation` (a `replay-safe` operation), runs the operation again, since that makes no further effect. When
  that second run does nothing (a refusal, or a defect in `plan`), the key is marked unknown again, not released: it
  says nothing of the first run (`ATIP-0043 1` step 8). Only a first run, and the run after a reconciler found the work
  never started, release a key.
- The signal for "the work cannot have started" is the handler's own answer, not a marker it must remember to call: a
  handler that knows nothing happened refuses, and anything it did not answer is unknown once it was entered. A
  `started()` marker would make every handler that forgets it release a key whose work did start.
- The claimer of an unknown key runs `reconcile` (`ATIP-0043 1` step 5). `done` settles the key with that answer,
  `not-started` runs the work under the claim (no release and reservation anew, which would let two repeats start it),
  and a failure that ran settles the key. A refusal answers the claimer alone, and `unknown`, a defect or no
  reconciler answers the operation's `REQUIRED` code, with the inspection step as `hint` and `meta.next[0]`; both put
  the key back to unknown, and the next waiter claims it in turn.
- The package cannot enforce that "a new key MUST NOT start the same work meanwhile": two keys are two requests, and
  only the system that holds the effect knows that they mean the same work (the same deployment). The handler checks
  that system before it starts work under a new key; the package keeps the unknown key reserved.

## 4. What is checked at declaration time

The package fails fast when modules load (`defineError`, `defineOperation`, `defineTool`) so malformed catalogs cannot
reach production:

- **`defineError` (`src/codes.ts`):** checks that `code` is either a core code or matches `<SUBJECT>_<CONDITION>`
  (`ATIP-0002 2.1` across the sixteen conditions, `LIMITED` included), rejects `retryable` when specified on a core code or
  on any condition other than `FAILED`, `INCOMPLETE` or `TIMEOUT` (`ATIP-0002 2.3`), and allows `verdict: true` only on a
  `FAILED` code (`ATIP-0002 5.1`).
- **`argumentEntries` (`src/schemas.ts`):** checks lower camelCase argument names not ending in `Id` (`ATIP-0018 1.4`),
  rejects reserved CLI flag names (`json`, `input`, `help`, `version`, `ATIP-0019 4.3`), requires non-empty `description`
  (`help`), checks `cli.count` (only on a non-repeatable `integer`) and `boolean` defaults (must not default to `true`),
  checks that shared or reserved arguments keep their tagged name and value type, refuses an argument that is no value
  type, a check its JSON Schema leaves out, a pattern flag, a member with no JSON form, a recursive schema, a restriction
  of a repeatable argument's list, and a domain outside ATIP-0020 at any depth (`src/domain.ts`). Each refusal names the
  operation, the argument, the member and the rule.
- **`outputJson` and `assertPublishable` (`src/schemas.ts`):** refuse a published schema (an output, an event, a batch
  report or a named schema) outside the subset of ATIP-0022 7 rule 17.
- **`defineCollection` (`src/collection.ts`) and `defineOperation` (`src/operation.ts`):** checks the collection and
  operation id grammar (`[collection "."] verb`, kebab-case words, at most 64 characters, `ATIP-0018 1.1`), rejects the
  reserved names `schema` and `skills` (ATIP-0018 1.3` R5), checks the five standard verbs (`list`, `get`, `create`,
  `update`, `delete`) and requires `on: "collection"` or `on: "item"` on custom collection actions (`ATIP-0018 1.5`),
  checks the collection's query registry (ATIP-0031 and ATIP-0032), enforces that `idempotency` is declared if and only if `effect` is
  `"write"` or `"destructive"` (`ATIP-0008 3`), requires `{ plan, commit }` plus `commit` and `planDigest` inputs on
  `destructive` operations (`ATIP-0041 1.1`), requires at least one output and at least one example (`ATIP-0022 5.1`), allows
  at most one stream output, rejects `idempotencyKey` on stream operations, rejects `batch` on `destructive` operations
  (`ATIP-0047 2.1`), requires `reconciliation`, with a code whose condition is `REQUIRED`, of an operation that
  takes `idempotencyKey` and is neither `read` nor `replay-safe` (`ATIP-0043 1` step 5), and refuses
  `IDEMPOTENCY_KEY_CONFLICT` in `errors`, a validator or a constraint of an operation without `idempotencyKey`
  (`ATIP-0022 5.2`, `ATIP-0043 1` step 4).
- **`buildCatalog` and `defineTool` (`src/catalog.ts`, `src/tool.ts`):** checks kebab-case tool name (`ATIP-0001 1.5`) and
  `surface` (`^v[1-9][0-9]*$`, `ATIP-0022 3.1`), requires at least one guide at `level: "L2"` (`ATIP-0046 1`), enforces the
  collision and shape rules R1 to R5 and parent-before-child collection order (`ATIP-0018 1`, `ATIP-0022 3.1`), requires
  `reserved.id` on item operations and `reserved.parent` on operations of a child collection, checks that `where`,
  `sort` and `include` appear only on `read` operations of a collection with a query registry (`ATIP-0031 1.1`), rejects a
  `sharedArgument` one operation declares otherwise, rejects an explicit `fields` argument when an output already
  implies it (`ATIP-0019 5.1`), validates every operation's `examples` through `validate` (ATIP-0022 7 rule 11), verifies
  that every `async.monitor` is a `read` operation of the tool taking `id`, `wait` and `timeout` (`ATIP-0044 1.1`), requires
  an `idempotency` store on `defineTool` when any operation takes `idempotencyKey` (`ATIP-0043 1`), checks that every error
  code listed on an operation is in the error registry, and checks on each example that `reconciliation.inspect` names a
  `read` operation of the tool.
- **`buildCatalog`, the created item (`src/catalog.ts`):** of a collection's `create` without `async`, requires the data
  of every report and artifact output, and the end result of a stream output, to be an object with a required string
  `id` (`ATIP-0018 1.5`, `ATIP-0014` Table T3); with `dryRun`, one such output is enough. The published JSON Schema is
  read through `$ref`, every member of an `allOf` and every branch of a `oneOf` or `anyOf`; a reference to no named
  schema, or one that only circles back, states nothing. A report output that declares `fields` with `records: ""` lists
  `id` in `keep`, so field selection cannot cut it (`ATIP-0030 1.1`).

## 5. How tests hold the package to the specification

Seven test suites in `packages/atip/test/` pin the implementation to `spec`, `schema` and `examples`, and `just
check-acme` runs the checker (`crates/atip-check`) against acme on the three bindings at L2: `test/cli.ts` (the CLI,
its world and idempotency keys as files in the working directory) and `test/serve.ts` (HTTP and MCP).

1. **Exchange replay (`test/exchanges.test.ts`).** Rebuilds the reference tool `acme` twice with `defineOperation` and
   `defineTool`, with zod inputs (`test/acme.ts`) and with Effect Schema inputs and outputs (`test/acme-effect.ts`), on
   one set of handlers (`test/acme-common.ts`). It replays every recorded session in `examples/cli/`, `examples/http/`
   and `examples/mcp/` through `runCli`, `fetchHandler` and `mcpHandler` against each, comparing every envelope, exit
   code, HTTP status and header, SSE stream event, and MCP JSON-RPC response or progress notification against the
   normative examples. The Effect acme's answers are compared without its output schemas, which the next suite covers.
2. **Catalog equality (`test/catalog.test.ts`).** Queries each acme's `schema` operation for every
   `schema-<kind>-acme*.json` file in `examples/core/` (`tree`, `collection`, `operation`, `schemas`, `errors`, `error`,
   `warnings`, `warning`) and asserts exact structural JSON equality. For the Effect acme, `EFFECT_OUTPUT_SCHEMAS`
   lists every place where its published output schemas word the recorded ones differently.
3. **Decoder parity (`test/decoder-parity.test.ts`).** Holds the Effect decoder of each wire shape in `src/wire/` to the
   verdict of its published file in `schema/`. It compares the two on every example, on one-step changes of the
   examples, and for each definition by itself ([D68](../decisions/D68-schemas-from-declarations.md)).
4. **Adapter edge cases (`test/adapters.test.ts`).** Covers CLI `--input` framing, control arguments inside `--input`,
   argv/`--input` conflicts, comma lists, constraints, NDJSON batches on stdin, `--input -` on a TTY, `--help` and
   `--version` in text and `--json` modes, HTTP body size limits, MCP framing errors and stdio transport, and package-computed
   plan digests.
5. **Handler type safety (`test/define-types.test.ts`) and smoke (`smoke.mjs`).** `bun run typecheck` verifies with
   `@ts-expect-error` that undeclared error failures, wrong output shapes, and unknown argument accesses do not compile;
   `bun run smoke` runs the built `dist/` package on both Node and Bun.
6. **Schema refusals (`test/schemas.test.ts`).** Each refusal of section 4 that depends on a schema library, for zod
   and Effect Schema: a check without a JSON Schema, a pattern without the `u` flag, `Schema.optional`, `Schema.Number`,
   a pattern outside I-Regexp, a list restriction, a shared argument declared twice, and published schemas outside ATIP-0022 7 rule 17.
7. **Idempotency keys (`test/idempotency.test.ts`).** A refusal frees a key and a waiter runs; a refused second run of
   an unknown key keeps it; a replay-safe operation's throw frees it too; a handler that broke after its effect leaves
   the key unknown, so a repeat is the `REQUIRED` refusal and the effect ran once; requests waiting on that key are
   answered; a reconciler that finds the work done settles the key and one that finds it never started frees it; and
   the declaration rules of section 4.

## 6. Known limits

- **No idempotency replay on stream operations.** `defineOperation` refuses an operation that declares both a `stream`
  output and `idempotencyKey`: the core does not buffer and replay stream event sequences.
- **Simple word matching for `schema` with `search`.** `search` (`src/catalog.ts`, `ATIP-0026 1.1`) splits the query on
  non-alphanumeric characters into words longer than two characters and ranks operations by how many query words prefix-match
  words in the operation's id or summary (ties broken by catalog order).
- **Default CLI text mode is indented JSON.** When `--json` is omitted on the CLI, `writeEnvelope` (`src/cli.ts`)
  prints `skills.get` guide text (and `skills.list` lines) directly, calls `spec.text(data)` when the operation provides
  a custom formatter (or raw bytes for an `artifact`), and otherwise prints `JSON.stringify(data, null, 2)` on stdout
  and `<tool>: <message>` (plus `hint: <text>`) on stderr.
