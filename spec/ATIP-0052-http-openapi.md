---
id: ATIP-0052
title: Derived OpenAPI document
status: candidate
requirement: mandatory
binds: [tool]
wire: atip/2
depends: [ATIP-0004@3.2, ATIP-0025@1.2, ATIP-0038@3.4]
conformance: spec/coverage.json
implemented-in: [packages/atip, crates/atip]
x-level: L1
revisions:
  - {rev: "1.0", date: "2026-12-03", class: major, author: atip-COL, reviewer: Spec2Review, summary: "first numbered draft: the OpenAPI 3.2.1 document derived from the HTTP catalog, and how a client finds it, moved from the HTTP binding without a change of rule"}
  - {rev: "2.0", date: "2026-12-05", class: major, author: atip-COL, reviewer: Pr86Review, summary: "the derived document is self-contained and typed: the contract's schemas it names (the answers of schema and skills.get) are open components atip.<file>.<def> in a typed profile, no $ref names a published $id, and no collection or root operation is named atip; a client generated from it is fully typed (issue #83)"}
  - {rev: "2.1", date: "2026-12-05", class: minor, author: atip-COL, reviewer: Pr86Review, summary: "1.1 item 5: a tool whose client is generated from the derived document SHOULD keep its own operation schemas free of the keywords a generator cannot type (not, patternProperties, propertyNames in a union, multi-type type arrays, enum of objects or arrays); a checker names each one (issue #83 follow-up)"}
  - {rev: "3.0", date: "2026-12-06", class: major, author: atip-COL, reviewer: Pr86Review, summary: "1.1 item 5: the derived document marks its selector unions so that a generated client reads a selector value a later minor adds: a oneOf whose arms are selected by a string member carries a discriminator with a default arm (Unknown, which allows only a selector no arm names, so the arms stay exclusive); enums stay closed and typed and a note names the generator options that keep unknown enum values open; the StreamItem arms are titled; the served document of an existing tool no longer equals the derivation (L1.http-openapi), so a major"}
  - {rev: "3.1", date: "2026-12-10", class: minor, author: atip-COL, reviewer: ReplayedDocsReview, summary: "1.2: a replayed credential answers `401` on the discovery routes too (ATIP-0038 Table T10 step 1)"}
  - {rev: "3.2", date: "2026-12-23", class: minor, author: atip-COL, reviewer: CloseReview, status: candidate, summary: "candidate: every MUST names its check in `spec/coverage.json`, or the reason why no program can judge it"}
  - {rev: "3.3", date: "2026-12-28", class: minor, author: atip-COL, reviewer: Read022, status: candidate, decision: decisions/D73-timeout-503.md, summary: "1.1: a `TIMEOUT` of a tool that declares `2.1` is listed under `503`, whose description also says what `UNAVAILABLE` says where the operation has both (ATIP-0014 3); candidate"}
  - {rev: "3.4", date: "2026-12-30", class: minor, author: atip-COL, reviewer: NeonReview, summary: "1.1: the contract's schemas the document carries are those the tool is built with, with the OPTIONAL members of a later minor for a tool that declares `2.0` too"}
---

# ATIP-0052: Derived OpenAPI document

This specification defines, in the `atip/2` contract, the OpenAPI 3.2.1 document that an HTTP tool derives from its catalog, and how a client finds it.

The key words MUST, MUST NOT, REQUIRED, SHOULD, SHOULD NOT, RECOMMENDED, MAY and OPTIONAL are to be read as in BCP 14 (RFC 2119, RFC 8174) when, and only when, they appear in all capitals.

## 1. Derived OpenAPI 3.2.1 document (`GET {base}/{surface}/openapi.json`, Table T11)

1.1. At L1, the server MUST serve `GET {base}/{surface}/openapi.json` returning an OpenAPI 3.2.1
(`"openapi": "3.2.1"`) JSON document with `Content-Type: application/json` and the caching headers of ATIP-0016 1. The OpenAPI
document is a pure deterministic function of the HTTP `schema` catalog and error registry, in catalog order, and (for the
contract's schemas it carries, item 5) of the schemas of the contract the tool is built with; it is never hand-written.
Those schemas list the OPTIONAL members of the newest minor they have, so the components `atip.<file>.<def>` of a tool
that declares `2.0` list them too:

1. **Top-level metadata (`info` and `x-atip`)**:
   - `openapi`: `"3.2.1"`.
   - `info.title`: the tool name (`meta.tool`).
   - `info.version`: the tool version (`meta.toolVersion`).
   - `info.description`: at L1, `"<tool> over HTTP: operations under /{surface}. The operation schema describes every
     collection, operation, argument and error."`; at L2, `"<tool> over HTTP: operations under /{surface}. The operation
     schema describes every collection, operation, argument and error; the guides are the operations skills.list and
     skills.get."` (`<tool>` is `meta.tool`, `{surface}` is `tree.surface`).
   - `info.x-atip`: `{"contract": "atip/2", "contractVersion": "<declared minor>", "surface": "<tree.surface>", "level":
     "<L1|L2>"}`.
2. **Paths (`paths`)**: For each operation in `tree.operations` in catalog order, fold its route `/{surface}/...` and
   method (`get`, `query`, `post`, `patch`, `delete`) by ATIP-0037 1.2 and 2.2:
   - A `read` operation that takes no body arguments (only `id`, `parent` and control arguments) emits a `get` operation
     object on its path item (`operationId: "<operation>"`).
   - A `read` operation that has a `required: true` body argument emits a `query` operation object on its path item
     (`operationId: "<operation>"`).
   - A `read` operation that accepts optional body arguments (such as `c.list` with `where`/`sort`/`include`, or
     `schema`) emits both `query` (`operationId: "<operation>"`, the operation's full form accepting every argument) and
     the bodiless `get` (`operationId: "<operation>.get"`; a verb cannot contain a dot, so the `.get` suffix cannot
     collide with any operation id, and no `$` appears in an `operationId`) on its path item.
   - A `write` or `destructive` operation emits its single `post`, `patch` or `delete` operation object
     (`operationId: "<operation>"`).
   - Each operation object carries `summary`, `description` (set to `effectNote` when present), `x-atip-effect`
     (`"read"`, `"write"`, `"destructive"`), and `x-atip-idempotency` (when `idempotency` is present).
   - **`parameters`**: ordered as path parameters first in path order (`parent`, then item `id`, when present in the
     route), then query parameters (`in: "query"`) for each of the six control arguments the operation accepts in the
     order of the control-argument table (`commit`, `planDigest`, `limit`, `cursor`, `all`, `fields`, ATIP-0019 4.1), then, on `post`, `patch` or `delete` operations that accept `idempotencyKey`, the header parameter
     (`in: "header"`, `name: "Idempotency-Key"`). Each parameter's `schema` is taken from `Input.properties`
     (`Input.properties.idempotencyKey` for `Idempotency-Key`), and every parameter object carries `required`
     explicitly: `true` on a path parameter, and the argument's `required` (`true` or `false`) on a query or header
     parameter.
   - **`requestBody`**: omitted on `get` and `delete`; present on `query`, `post` and `patch` as
     `{"required": true, "content": {"application/json": {"schema": <BodyInput>}}}`, where `<BodyInput>` is the
     operation's derived `Input` schema with the path (`id` on item operations, `parent`), query (the six control
     arguments) and header (`idempotencyKey`) properties removed from `properties` and `required`, and with any
     `#/schemas/<X>` references (such as `Where` and `Include`) rewritten to
     `"#/components/schemas/<operation>.<X>"`, and any reference to a published `$id` rewritten as item 5 says.
3. **Responses (`responses`)**:
   - **Success response**: status `"202"` when the operation declares `async` (ATIP-0051 1.1), `"201"` when the operation is
     `c.create` without `async` (ATIP-0014 2), and `"200"` otherwise. An operation whose success status is `"202"` or `"201"`
     and that can answer without doing its work, because it declares `dryRun` or its `effect` is `"destructive"` (a
     preview), lists `"200"` as well: a preview or a dry run accepts no work and creates nothing, so it answers `200`
     (ATIP-0014 Table T3). The members of `responses` have no order. Each success response carries the fixed `description` of Table T12:
     - For a `report` output: `"content": {"application/json": {"schema": {"type": "object", "required": ["ok", "data",
       "meta"], "properties": {"ok": {"const": true}, "data": <dataSchema>, "meta": <MetaFragment>}}}}`, where
       `<dataSchema>` is `{"$ref": "#/components/schemas/<operation>.<Name>"}` for a single report output or
       `{"oneOf": [...]}` for several report outputs.
     - For a `stream` output: status `"200"` with `"content": {"text/event-stream": {"itemSchema":
       {"$ref": "#/components/schemas/<operation>.StreamItem"}}}` (using OpenAPI 3.2.1's `itemSchema` on the media type
       object, where `<operation>.StreamItem` is the `oneOf` of `start` (title `Start`), `event` (title `Event`) referencing
       `#/components/schemas/<operation>.<EventName>`, and `end` (title `End`) referencing
       `#/components/schemas/<operation>.<ResultName>`, with `<EventName>` and `<ResultName>` taken from the stream
       output's `eventRef` `"#/schemas/<EventName>"` and `schemaRef` `"#/schemas/<ResultName>"` in `operation.outputs`,
       ATIP-0022 5.3).
   - **Error responses**: one response entry for each HTTP status code that the operation's
     declared `errors` plus its implied core codes (ATIP-0022 5.2, excluding the CLI-only `INPUT_CONFLICT` and
     `BATCH_INCOMPLETE`) map to under ATIP-0014 Table T3 (ATIP-0014 3), including `400` (framing and `OPERATION_REQUIRED`), `401`
     (`AUTHENTICATION_REQUIRED`), `404` (`OPERATION_NOT_FOUND`), `410` (when the operation has an `EXPIRED` code and item
     `id`), `413` (`INPUT_TOO_LARGE`), `415` (on `query`, `post` and `patch` methods), `422` (`INPUT_INVALID`, and any
     `FAILED` code with `verdict: true` or `UNVERIFIABLE`), `429` (when the operation has a `LIMITED` code), `500`
     (`INTERNAL`, `CORRUPT`, non-verdict `FAILED`, `INCOMPLETE`), `501` (`UNSUPPORTED`), `503` (`UNAVAILABLE`, and
     `TIMEOUT` of a tool that declares `2.1`), and `504` (`TIMEOUT` of a tool that declares `2.0`); each
     has the fixed `description` of Table T12 and
     `"content": {"application/problem+json": {"schema": {"$ref": "#/components/schemas/FailureProblem"}}}`.
4. **Status descriptions (Table T12).** The `description` of every response is fixed by its status:

   | Status | `description` |
   |---|---|
   | `200` | `Success` |
   | `201` | `Created` |
   | `202` | `Accepted: the work was started and is not done` |
   | `400` | `Refused: malformed request frame or missing prerequisite` |
   | `401` | `Refused: authentication is required` |
   | `403` | `Refused: the caller is not permitted` |
   | `404` | `Refused: a named object or route does not exist` |
   | `409` | `Refused: the request conflicts with the target's state or an earlier answer` |
   | `410` | `Refused: the target item has expired` |
   | `413` | `Refused: the request is too large or too complex` |
   | `415` | `Refused: the media type is not application/json` |
   | `422` | `Unprocessable: an argument value is invalid or a check verdict is negative` |
   | `429` | `Refused: rate or quota limit exceeded; repeat after Retry-After` |
   | `500` | `The operation failed, or the tool did` |
   | `501` | `Refused: not supported here` |
   | `503` | `Refused: unavailable now; repeat later` (`UNAVAILABLE`); `The wait ran out of time` (`TIMEOUT`); `Refused: unavailable now; repeat later. The wait ran out of time` (both) |
   | `504` | `The wait ran out of time` |

5. **Components (`components.schemas`)**: holds `FailureProblem`
   (`{"type": "object", "required": ["type", "title", "status", "detail", "ok", "error", "meta"], "properties": {"type":
   {"type": "string"}, "title": {"type": "string"}, "status": {"type": "integer"}, "detail": {"type": "string"},
   "instance": {"type": "string"}, "ok": {"const": false}, "error": <ErrorFragment>, "meta": <MetaFragment>}}`, where
   `<ErrorFragment>` requires `["code", "message", "retryable", "refused"]` and `<MetaFragment>` requires `["contract",
   "contractVersion", "schemaVersion", "tool", "toolVersion"]` with `contract: {"const": "atip/2"}`), followed by each
   operation's schemas from `schemas` (excluding `Input`, and including the schemas `Input` reaches such as `Where*` and
   `Include`) under the key `"<operation>.<Name>"`, with internal `#/schemas/<X>` references rewritten to
   `"#/components/schemas/<operation>.<X>"` and `required` removed from object cut nodes at and below the records (and
   included relation cut nodes) of any output declaring `fields` (ATIP-0030 5, ATIP-0032 2), followed by the contract's
   schemas the document names, in name order:
   - **Self-contained.** No `$ref` of the document names a schema by a published `$id` (`https://atip.chorok.dev/2/…`,
     ATIP-0004 2.5), and every `$ref` of it is `"#/components/schemas/<name>"` of a component it holds. A `$ref` to a
     published `$id` in an operation's schemas or request body (`schema` answers with
     `https://atip.chorok.dev/2/catalog.schema.json#/$defs/data`, `skills.get` with
     `https://atip.chorok.dev/2/guide.schema.json`) is rewritten to `"#/components/schemas/atip.<file>.<def>"`, where
     `<file>` is the schema file's name without `.schema.json` and `<def>` the name of the entry of its `$defs`
     (`atip.catalog.data`, `atip.registry-entry.reason`); a reference to a whole file is `"atip.<file>"`
     (`atip.guide`). The document holds that component and, in turn, the component of every schema of the contract that
     one refers to, and no other: the closure of the references, not the whole contract. A component of the contract
     is the schema of the published file of the declared minor as the typed profile below leaves it, without its `$id`,
     `$schema` and `$defs`, and each `$ref` inside it (`#/$defs/<name>` or a published `$id`) names a component by the
     same rule. The names that begin `atip.` are the contract's: a tool has no root operation named `atip` and no
     collection named `atip`, since the components of its operations (`<operation>.<Name>`) would begin so, and its
     catalog is refused otherwise.
   - **Typed profile.** A generator types what a schema says in a fixed set of keywords; the contract's schemas are
     written in more. In a component of the contract (and in no other schema of the document): `additionalProperties:
     false` and `patternProperties` (in the contract always the `x-` members of ATIP-0004 3.1 on a closed object) are
     replaced by `additionalProperties: true`, so that a client built from a component ignores a member it does not
     know, as a caller does (ATIP-0005 1.1, ATIP-0004 2.5); `not` and `propertyNames` are dropped; a `type` array that
     lists more than one type besides `null` is replaced by a `oneOf` with one `{"type": "<type>"}` per listed type, in
     the listed order; a branch of an `allOf` that has none of `properties`, `$ref`, `type`, `items`, `enum`, `const` and
     `additionalProperties` is dropped, and an `allOf` left with no branch is removed. Each of these only loosens: it
     admits every document the published schema admits, in the open reading ATIP-0004 2.5 gives a caller.
   - **A tool's own schemas.** The profile does not apply to the schemas of a tool's operations (their outputs, events
     and derived `Input`), which the document copies as the catalog holds them. A tool whose client is generated from
     the document SHOULD keep them to the keywords a generator types, and so free of `not`, `patternProperties`,
     `propertyNames` inside an `anyOf` or a `oneOf` (a generator maps a `propertyNames` beside the other keywords of an
     object, and refuses it only in a union, as swagger_parser's structural union mapper does), a `type` array that
     lists more than one type besides `null`, and an `enum` with an object or an array among its values. (`if`, `then`,
     `else`, `unevaluatedProperties` and `dependentSchemas` are outside the subset that ATIP-0022 7 rule 17 allows in any
     schema.) A checker names each occurrence by the operation and the JSON Pointer of the keyword in the `schemas`
     member of that operation's `schemas` answer (`/<Name>/properties/…`, from the root of that member); it is advice and
     never a failure.
   - **Unions.** A generator matches the arm of a union by what the arm holds, the value of every member included, so a
     document that holds a value a later minor adds (a `binding`, an `effect` or a `kind` this version does not list)
     matches no arm and is refused, where a caller does not fail it (ATIP-0005 1.1). The document marks its selector
     unions so that a generator can read such a selector value as an arm `Unknown`. This applies to every `oneOf` of
     `components.schemas`, the contract's and a tool's own alike, after the typed profile:
     **A selector union.** A `oneOf` in a component (at any depth) of two or more arms, each an object (`type:
        "object"`; a `$ref` to another component, or inline), that all declare one member as a string `const` or an `enum`
        of strings, with no string for two arms and with at most one arm that does not require the member, is selected by
        that member, its selector (the member that sorts first when several qualify). It carries a `discriminator`:
        `propertyName` is the selector; `mapping` maps each string to the arm that names it (the `$ref` of an arm that is
        a component, the JSON pointer `#/components/schemas/<name>/…/oneOf/<index>` of an inline arm, its reference tokens
        escaped as RFC 6901 3 says and percent-encoded as RFC 6901 6 says); `defaultMapping` names the arm that reads a
        document without the selector or with a string no arm names: the arm that does not require the selector, when
        there is one (an output that is a report has no `kind`; the arm is not changed and no arm is added, since a report
        without `kind` would match both), and otherwise a last arm added to the `oneOf`, `{"title": "Unknown", "type":
        "object", "required": ["<selector>"], "properties": {"<selector>": {"type": "string", "pattern": "^(?!(?:<v1>|<v2>|…)$)"}},
        "additionalProperties": true}`, where `<v1>`, `<v2>`, … are the strings the arms name, in the order of the arms, each
        with the characters `\ ^ $ . * + ? ( ) [ ] { } |` escaped by a backslash. The members sort by UTF-16 code units, and an arm
        that is a `$ref` to the component that holds the union is not a selector arm. The selector unions of the contract are `atip.catalog.data`
        (`kind`), `atip.catalog.output` (`kind`), `atip.catalog.constraint` (`rule`), `atip.batch-report.item` (`status`)
        and `atip.stream-line` (`type`); the `<operation>.StreamItem` of a stream is one (`type`). `atip.envelope` is
        selected by `ok`, a boolean, and a tag is a string: it has no discriminator.
     Marking changes no arm and no component, and adds one arm only where it is stated above. The document admits every
     document the published schema admits, each by the one arm that admitted it (the arms of a union stay mutually
     exclusive for a validator that ignores `discriminator`), and now also an object whose selector no arm names, which
     the published schema refuses; the document is a view for generating clients and does not validate an answer (the next
     item). Marking again changes nothing. Enums stay closed and typed: the document lists the values this version knows,
     and a generated client types them. Reading a value a later minor adds to an enum, or a value in an arm of a union that
     no member selects (the `ok` union, a tool's own), is the generated client's task, which it does with its generator's
     options; a client treats an `Unknown` arm, or the default arm, as ATIP-0005 1.1 says of that member. A generator that
     cannot read `discriminator` reads the `oneOf` as it did before.
     *Note, not a requirement on a product:* swagger_parser 2.4.0 keeps such values open with `unknown_enum_values:
     preserve`, `unmatched_union_values: preserve` and `unknown_discriminator_values: preserve`.
   - **A view for generating clients.** The document is the view of the contract for a tool that generates a client from
     it, and for nothing else. The schemas of `schema/` stay the contract: a caller that validates an answer validates it
     against them (ATIP-0004 1.1, 2.5), never against these components, which are looser and omit the rules that need
     `not` or a conditional branch (ATIP-0022 7 holds the rules a schema cannot state, and the checker applies them).

1.2. **Discovery routes.** `GET {base}/{surface}/openapi.json`, `GET {base}/{surface}/schema/errors/{CODE}` and
`GET /.well-known/api-catalog` answer `GET`, `HEAD` and `OPTIONS`; every other method answers `405` with
`Allow: GET, HEAD, OPTIONS`. ATIP-0038 Table T10 step 1 applies to the discovery routes as to every route (an invalid, expired or replayed
credential answers `401`), and step 3 applies where the deployment requires a caller for `schema`.

1.3. **Well-known API catalog (RFC 9727).** A deployment SHOULD serve `/.well-known/api-catalog` (RFC 9727) containing
a `service-desc` link relation pointing to `{base}/{surface}/openapi.json`, under the rules of 1.2. `atip/2` defines no
custom `/.well-known/` URI of its own.
