---
id: ATIP-0019
title: Input document
status: candidate
requirement: mandatory
binds: [tool]
wire: atip/2
depends: [ATIP-0018@3.1, ATIP-0022@2.0]
registers: [catalog-rules, core-codes, reasons, unknown-values]
conformance: spec/coverage.json
implemented-in: [packages/atip, crates/atip]
x-level: L1
revisions:
  - {rev: "1.0", date: "2026-12-03", class: major, author: atip-COL, reviewer: Spec2Review, summary: "first numbered draft: the input document, the value types, the derived `Input` schema, the reserved arguments, the argument object and the size bound, moved from the core and Annexes S and V without a change of rule"}
  - {rev: "2.0", date: "2026-12-03", class: major, author: atip-COL, reviewer: Spec2Review, decision: decisions/D64-id-admits-colon-and-at.md, summary: "the `domain.pattern` of the reserved arguments `id` and `parent` is `^[A-Za-z0-9._~:@-]+$`; an operation that defines a shared argument in full may change `required`, `default`, the `cli` member except `cli.valueName` and an enum to a subset, and keeps its `valueType`, `repeatable` and `domain` (stated in `ATIP-0027` 1.3)"}
  - {rev: "3.0", date: "2026-12-05", class: major, author: atip-COL, reviewer: Spec2Review, decision: decisions/D63-level-is-per-sentence.md, summary: "the bound on a request body is stated at L0: at L0 every request body has a bound and a body over it is refused before JSON parsing; the bound of an operation is its `input.maxBytes`"}
  - {rev: "4.0", date: "2026-12-05", class: major, author: atip-COL, reviewer: Spec2Review, decision: decisions/D63-level-is-per-sentence.md, summary: "the L0 bound on a request body is the `input.maxBytes` of an operation once the tool serves operation documents, and one bound of the tool's own before that; a CLI `--input` payload is bounded before its JSON is parsed"}
  - {rev: "4.1", date: "2026-12-23", class: minor, author: atip-COL, reviewer: CloseReview, status: candidate, summary: "candidate: every MUST names its check in `spec/coverage.json`, or the reason why no program can judge it"}
---

# ATIP-0019: Input document

This specification defines, in the `atip/2` contract, what an operation takes: one JSON object of arguments, how an argument is declared, its value types, the derived `Input` schema, the reserved arguments, and the size bound.

The key words MUST, MUST NOT, REQUIRED, SHOULD, SHOULD NOT, RECOMMENDED, MAY and OPTIONAL are to be read as in BCP 14 (RFC 2119, RFC 8174) when, and only when, they appear in all capitals.

## 1. The input document and its value types

1.1. An operation takes one JSON object, the **input document** (its **arguments**). It has no positional array and
no `null` value except inside a `json` argument's value (and `where` forbids `null` inside its value as well,
ATIP-0031 3). Every argument has a core `valueType`:

| Core `valueType` | JSON value in the input document | Default and constraints |
|---|---|---|
| `boolean` | `true` or `false` | Default is `false` (omitted in `schema`); never `required` or `repeatable` |
| `integer` | A JSON integer within ±(2^53−1) | section 2; numeric strings are not accepted |
| `number` | A finite binary64 JSON number | section 2; numeric strings are not accepted |
| `string` | A JSON string | Domain keywords in ATIP-0020 2–3 |
| `enum` | A JSON string in `possibleValues` | `possibleValues` is required; no `domain` |
| `path` | A JSON string naming a file-system path | Only where tool and caller share a file system (ATIP-0025 2.1) |
| `json` | Any JSON value except a top-level `null` | Domain keywords in ATIP-0020 2 (or `Where` / `Include` schema for `where` / `include`, 3.1) |

A repeatable argument (`repeatable: true`, including a CLI variadic operand, ATIP-0033 3.1) takes a
JSON array of values of its `valueType`. The array is non-empty when the argument is `required` and may be empty
otherwise; an empty array passes no values, as omitting the key does. An argument with `cli.count: true`
(ATIP-0033 3) has `valueType: "integer"`, a non-negative integer domain (`minimum: 0`), and default `0`.

## 2. Numbers

`integer` values, integer defaults and the numeric keywords of an integer domain lie within ±(2^53-1), where a JSON
parser, JavaScript and a Rust `i64` agree. A value outside it is invalid (`INPUT_INVALID` or the operation's
registered finer code for that argument, ATIP-0002 4.2) and is never rounded into range; an identifier that
can exceed it is a `string` with a `pattern`. In an input document, `integer` and `number` values are JSON numbers,
never numeric strings (1.1).

`number` values, defaults and domain bounds are finite binary64 values; a number too large for binary64 is invalid
(on argv in the CLI binding, a numeric word denotes the nearest binary64 value, ATIP-0033 2). Numbers
inside a `json` value are not normalised: they follow I-JSON (RFC 7493 §2.2), and a tool MAY refuse an integer beyond
±(2^53-1) or a number beyond binary64 inside one.

## 3. The derived `Input` schema

3.1. **Derived `Input` schema.** Each operation has one derived JSON Schema (draft 2020-12), **`Input`**: an object
schema `{type: "object", additionalProperties: false, properties, required?}` derived solely from the operation's full
argument set and its collection's `query` registry (ATIP-0022 7, and rule 3 of section 8):

- For the reserved argument `where`, the property schema is `{"$ref": "#/schemas/Where"}` (ATIP-0031 6);
  for the reserved argument `include`, the property schema is `{"$ref": "#/schemas/Include"}` (ATIP-0032 3).
- For every other argument, its value schema is built from its `valueType` (`"boolean"` → `{type: "boolean"}`;
  `"integer"` → `{type: "integer", minimum: -9007199254740991, maximum: 9007199254740991}` unless `domain` supplies its
  own lower or upper bound; `"number"` → `{type: "number"}`; `"string"` and `"path"` → `{type: "string"}`; `"enum"` →
  `{type: "string", enum: possibleValues}`; `"json"` → `{type: ["string", "number", "boolean", "object", "array"]}`
  unless `domain` supplies `type`) merged with the keywords of `domain` when present (for `limit` on a collection with
  `query`, `domain.maximum` is `query.limits.maxLimit`, ATIP-0031 4).
- When `repeatable` is `true`, the property schema wraps that value schema in `{type: "array", items: <value schema>}`,
  adding `minItems: 1` when `required` is `true`; otherwise the property schema is the value schema itself.
- If `help` is present on the argument object (absent on reserved arguments referenced by name), `description` is set to
  `help`; if `default` is present, `default` is copied to the property schema.
- `required` lists the arguments with `required: true` in argument order, and is omitted when none are required.

Multi-argument `constraints`, `validators` (ATIP-0023 1.1), the dot-segment and R2 rules on `id` and `parent` (ATIP-0018 1.4), and the
condition-count limit on `where` (ATIP-0031 4) are not encoded in `Input`; the tool enforces them and the
catalog states them.

## 4. Reserved and control arguments

4.1. **Reserved arguments** have one fixed meaning and shape in every tool. An operation that offers the behaviour
declares them by name in `arguments` (or implies `fields` when an output declares `fields`, 5.1):

| Name | `valueType` and domain | Meaning | Control |
|---|---|---|---|
| `id` | `string`, `domain.pattern` `^[A-Za-z0-9._~:@-]+$` | Target item identifier on `get`, `update`, `delete` and `on: "item"` actions (`required: true`, ATIP-0018 1.4) | No |
| `parent` | `string`, `domain.pattern` `^[A-Za-z0-9._~:@-]+$` | Parent item identifier on every operation of a collection with `parent` (`required: true`, ATIP-0018 1.2, 1.4) | No |
| `where` | `json` (schema `#/schemas/Where`, ATIP-0031 6) | Filter conditions on a collection with `query` (ATIP-0031 1.1, 2–4) | No |
| `sort` | repeatable `string` | Sort order field paths (`-field` for descending) on a collection with `query` (ATIP-0031 1.1, 5) | No |
| `include` | `json` (schema `#/schemas/Include`, ATIP-0032 3) | Related items to embed per item on a collection with `query.relations` (ATIP-0032 1.1, 2) | No |
| `commit` | `boolean` | Carry out the previewed destructive plan (ATIP-0041 1) | Yes |
| `planDigest` | `string` | Digest of the previewed plan to commit (ATIP-0041 1) | Yes |
| `limit` | `integer` (`minimum: 1`, and `maximum: query.limits.maxLimit` when `query` is declared) | Maximum number of items to return in one page (ATIP-0028 1) | Yes |
| `cursor` | `string` | Opaque continuation token from `meta.page.nextCursor` (ATIP-0028 1) | Yes |
| `all` | `boolean` | Return all items without a page bound (ATIP-0028 1) | Yes |
| `fields` | repeatable `string` (`fieldPath`, ATIP-0029 1) | Project `data` to the listed field paths (ATIP-0030 1.1) | Yes |
| `dryRun` | `boolean` | Run every check and precondition and change nothing (ATIP-0042 1) | No |
| `idempotencyKey` | `string`, `domain.pattern` `^[!-~]{1,255}$` | Caller-chosen retry identity (ATIP-0043 1): 1 to 255 printable ASCII characters, no space and no control character | No |
| `wait` | `boolean` | Wait for accepted work on a monitor operation (ATIP-0044 1.2) | No |
| `timeout` | `string` (duration, 7.1) | Maximum time a monitor with `wait: true` waits (ATIP-0044 1.2) | No |

An empty `planDigest` or `cursor` is refused by the codes that already govern them (`PLAN_STALE`, `CURSOR_INVALID`).
`id`, `parent` and `idempotencyKey` are bounded by their domains in `Input` (3.1) and the rules of ATIP-0018 1.4: an invalid
value is refused with `INPUT_INVALID`, reason `INVALID_VALUE`, `field` `"/id"`, `"/parent"` or `"/idempotencyKey"`.

4.2. The six **control arguments** (`commit`, `planDigest`, `limit`, `cursor`, `all`, `fields`) select a view of the
output or authorise a destructive commit. Control arguments are never bound by a paging cursor (ATIP-0028 1.2), never appear in
a CLI batch item, travel as URL query parameters on HTTP (ATIP-0037 3), and on the CLI are given only as
command-line flags, never inside `--input` (ATIP-0034 3; a control argument inside `--input` is refused
with `INPUT_INVALID`, reason `CONTROL_IN_DOCUMENT`). On MCP, control arguments are ordinary members of the operation's
input document `arguments`.

4.3. No operation defines an argument named `json`, `input`, `help` or `version`. Those four names are reserved for
CLI transport flags (ATIP-0010 1, ATIP-0033 4, ATIP-0034 1, ATIP-0035 1).

## 5. The argument object

5.1. **Arguments and the `cli` member.** Each entry in `operation.arguments` is either an argument object or a string
naming a shared argument in `tree.arguments` (ATIP-0022 3.1) or a reserved argument (4.1). An operation also accepts the
reserved arguments its document implies, which it does not list: `fields` when any entry in `outputs` declares
`fields`. Every other reserved argument the operation offers is listed (`"id"`, `"parent"`, `"where"`, `"sort"`,
`"include"`, `"limit"`, `"cursor"`, `"all"`, `"commit"`, `"planDigest"`, `"dryRun"`, `"idempotencyKey"`, `"wait"`,
`"timeout"`). On `get`, `update`, `delete` and `on: "item"` actions of a non-singleton collection, `"id"` has
`required: true` (and on the CLI `cli.position: 0`); on every operation of a collection with `parent`, `"parent"` has
`required: true`. An operation that overrides `required`, `default`, `cli` or an `enum` subset of a shared or reserved
argument defines the argument object in full. What the object of a shared argument may change, and what it keeps, is in
ATIP-0027 1.3. An argument object carries:

- `name` (REQUIRED): lower camelCase key (ATIP-0018 1.4).
- `help` (REQUIRED): non-empty description.
- `valueType` (OPTIONAL, default `"string"`): `"boolean"`, `"integer"`, `"number"`, `"string"`, `"enum"`, `"path"`, or
  `"json"` (1.1).
- `possibleValues` (REQUIRED when `valueType` is `"enum"`, omitted otherwise): array of valid enum strings.
- `required` (OPTIONAL, default `false`): boolean.
- `repeatable` (OPTIONAL, default `false`): boolean.
- `default` (OPTIONAL, default `null`, or `false` for `boolean`, `0` for `cli.count`): typed default value.
- `defaultNote` (OPTIONAL): how a runtime-computed default is found when `default` is absent.
- `domain` (OPTIONAL): value restriction in the JSON Schema subset of ATIP-0020.
- `cli` (OPTIONAL, CLI catalog only): `{position?, variadic?, short?, valueName?, env?, commaList?, count?}` holding
  command-line rendering and parsing facts (ATIP-0033 3). Catalogs served on HTTP and MCP omit `cli`.

## 6. Input bounds

6.1. **Input bounds.** At L0, every request body has a bound, and a body over it is refused before JSON parsing begins
(`INPUT_TOO_LARGE`, ATIP-0024 1.1). The bound is the `input.maxBytes` of the operation (ATIP-0022 5.1) once the tool serves operation
documents, and before that one bound of the tool's own for every request body. `input.maxBytes` also bounds every CLI `--input` payload before
its JSON is parsed, and `query.limits` bounds the depth, condition count, list length and page size of every query (ATIP-0031 4).

## 7. Times and durations

7.1. **Times and durations.** Times are RFC 3339 (a bare `YYYY-MM-DD` MAY mean UTC midnight). A duration string is one or
   more `<integer><unit>` pairs, units `ms`, `s`, `m`, `h`, `d` in decreasing order (`90s`, `1h30m`); a bare integer in
   a duration string means seconds.

## 8. Derived `Input`, reserved arguments and argument names in the catalog

3. **Derived `Input` and layered query schemas.** The `Input` schema in the `schemas` answer equals the schema derived
   from the operation's full argument set (3.1, ATIP-0022 6.1): `{type: "object", additionalProperties: false,
   properties, required?}`, with one property per argument from its `valueType`, `repeatable`, `possibleValues`,
   `domain`, `help` (as `description`) and `default` (or `{"$ref": "#/schemas/Where"}` for `where` and
   `{"$ref": "#/schemas/Include"}` for `include`, ATIP-0031 6, ATIP-0032 3), and `required` listing the required
   arguments. When the operation accepts `where` or `include`, the layered `Where*` and `Include` schemas in `schemas`
   equal the derivation from the collection's `query` registry (ATIP-0031 6, ATIP-0032 3).

8. **Reserved arguments.** A listed reserved argument (4.1) has its fixed shape (`id` and `parent` are
   `string` with `domain.pattern` `^[A-Za-z0-9._~:@-]+$`; `where` and `include` are `json`; `sort` and `fields` are
   repeatable `string`; `commit`, `all`, `dryRun`, `wait` are `boolean`; `planDigest`, `cursor`, `timeout` are `string`;
   `idempotencyKey` is `string` with `domain.pattern` `^[!-~]{1,255}$`; `limit` is `integer` with `minimum: 1`, and
   `maximum: query.limits.maxLimit` when the collection declares `query`). No operation defines an argument named
   `json`, `input`, `help` or `version`.

9. **Unique argument names.** Argument names are unique within an operation's full argument set.
