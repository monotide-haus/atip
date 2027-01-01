---
id: ATIP-0031
title: Query profile
status: candidate
requirement: optional
binds: [tool]
wire: atip/2
depends: [ATIP-0029@1.1, ATIP-0020@1.1, ATIP-0028@3.0, ATIP-0022@2.0]
registers: [reasons, reserved-arguments]
conformance: spec/coverage.json
implemented-in: [packages/atip, crates/atip]
x-level: L1
revisions:
  - {rev: "1.0", date: "2026-12-03", class: major, author: atip-COL, reviewer: Spec2Review, summary: "first numbered draft: how a caller filters and sorts a collection, moved from the core and Annexes Q and S without a change of rule"}
  - {rev: "1.1", date: "2026-12-23", class: minor, author: atip-COL, reviewer: CloseReview, status: candidate, summary: "candidate: every MUST names its check in `spec/coverage.json`, or the reason why no program can judge it"}
  - {rev: "1.2", date: "2027-01-01", class: minor, author: atip-COL, reviewer: IncludedRelationsReview, status: candidate, decision: decisions/D79-included-many-relations.md, summary: "7 rule 4: `defaultLimit` and target `<collection>.list` on `many: true` relations in `2.1`"}
---

# ATIP-0031: Query profile

This specification defines, in the `atip/2` contract, how a caller filters and sorts a collection: `where`, `sort`, the `query` registry a collection declares, its limits and the derived `Where` schemas.

The key words MUST, MUST NOT, REQUIRED, SHOULD, SHOULD NOT, RECOMMENDED, MAY and OPTIONAL are to be read as in BCP 14 (RFC 2119, RFC 8174) when, and only when, they appear in all capitals.

## 1. The query profile (`where`, `sort`, `include`)

1.1. A `list` operation (or any other `read` operation on a collection that declares `query` in its collection document,
ATIP-0022 4.1) accepts the reserved arguments `where`, `sort`, and, when `query.relations` is declared, `include` (`get` also
accepts `include` when `query.relations` is declared):

- `where`: a Mongo-style JSON filter object over the collection's declared `query.fields` using the eleven comparison
  operators (`$eq`, `$ne`, `$lt`, `$lte`, `$gt`, `$gte`, `$in`, `$nin`, `$exists`, `$contains`, `$startsWith`) and three
  logical operators (`$and`, `$or`, `$not`).
- `sort`: an array of field paths declared `sortable: true` (or `"id"`), with an optional leading `-` for descending
  order; the tool appends `"id"` ascending when the sort does not end with `"id"` or `"-id"`.

The `include` argument is defined in `ATIP-0032` 1.1. The allowed operators by value type, `null` and absence semantics, limit counting (`conditions`, `depth`, `listItems`, `maxLimit`), sort rules and the layered `Where` schemas in `schemas` are defined in sections 2 to 6; the interaction of `include` with `fields` and projected schemas, and the layered `Include` schema, are defined in `ATIP-0032`.

## 2. Operators by value type

1. A collection that is queried declares `query` in its collection document (ATIP-0022 4.1):
   `{defaultSort?, fields, relations?, limits}`. Each entry in `query.fields` declares a queryable field with `name` (an
   ATIP-0029 1 field path into the collection's item), `valueType` (default `"string"`), `possibleValues` (for `"enum"`),
   `domain` (ATIP-0020), `repeatable` (default `false`), `operators` (a non-empty subset of the eleven
   comparison operators), `sortable` (default `false`), and `help`.
2. A field's declared `operators` MUST be a subset of the operators allowed for its `valueType` and `repeatable` setting
   in the table below; a catalog that declares an operator outside its row is invalid. A request that uses an operator
   not listed in the field's `operators` is refused with `INPUT_INVALID`, reason `OPERATOR_NOT_ALLOWED`, `field` set to
   the JSON Pointer of the operator (`"/where/role/$lt"`), and `expected` listing the field's declared `operators`.

| Queryable field | `$eq` `$ne` | `$in` `$nin` | `$lt` `$lte` `$gt` `$gte` | `$exists` | `$contains` | `$startsWith` |
|---|---|---|---|---|---|---|
| `string` | Yes | Yes | Only when `domain.format` is `"date"` or `"date-time"` (compared chronologically) | Yes | Yes (substring match) | Yes (prefix match) |
| `enum` | Yes | Yes | No | Yes | No | No |
| `integer`, `number` | Yes | Yes | Yes | Yes | No | No |
| `boolean` | Yes | No | No | Yes | No | No |
| Any of the above with `repeatable: true` | No | No | No | Yes | Yes (an element equals the value) | No |
| `path`, `json` | Never queryable | — | — | — | — | — |

3. **Operator operands.** Each comparison operator takes an operand of the following shape; an operand of any other
   shape is refused with `INPUT_INVALID`, reason `INVALID_VALUE`, and `field` pointing to the operand
   (`"/where/joinedAt/$gte"`):

| Operator | Required operand |
|---|---|
| `$eq`, `$ne`, `$lt`, `$lte`, `$gt`, `$gte`, or a bare scalar value | One scalar value of the field's `valueType`, satisfying its `possibleValues` and `domain` |
| `$in`, `$nin` | A non-empty array of unique scalar values of the field's `valueType`, each satisfying `possibleValues` and `domain` |
| `$exists` | `true` or `false` |
| `$contains` | On a `string` field, a non-empty string (`minLength: 1`); on a `repeatable: true` field, one scalar value of the element's `valueType`, satisfying `possibleValues` and `domain` |
| `$startsWith` | A non-empty string (`minLength: 1`) |

4. String comparisons (`$eq`, `$ne`, `$in`, `$nin`, `$contains`, `$startsWith`) compare Unicode code points
   case-sensitively.

## 3. `null`, absence and empty values

1. **No `null` in `where`.** `null` anywhere inside `where` is refused with `INPUT_INVALID`, reason `INVALID_VALUE`, and
   `field` pointing to the `null` entry. Although `where` has `valueType: "json"`, the query profile forbids `null`.
2. **Testing for absence.** Absence of a field is queried with `{"<field>": {"$exists": false}}`. An item whose stored
   value for `<field>` is `null` counts as absent on every tool.
3. **Absent fields under other operators.** When a field is absent (or `null`) on an item, `$ne` and `$nin` match the
   item, and every other comparison operator (`$eq`, `$in`, `$lt`, `$lte`, `$gt`, `$gte`, `$contains`, `$startsWith`)
   does not match it.
4. **Empty `where`.** Only at the root of `where` (or at the root of `include.<relation>.where`), `{}` imposes no
   condition and is equivalent to omitting `where`.
5. **Empty operator arrays or objects.** `$and: []`, `$or: []`, `$not: {}`, an empty object `{}` as a member of `$and`
   or `$or` (`{"$and": [{}]}`), `$in: []`, `$nin: []` and an empty condition object `{}` for a field are refused with
   `INPUT_INVALID`, reason `INVALID_VALUE`, and `field` pointing to the empty array or object (in `where` and in
   `include.<relation>.where` alike).
6. **Conjunction of multiple keys.** Several comparison operators inside one field's condition object
   (`{"$gte": a, "$lt": b}`) and several keys inside one `where` object are joined with logical `and`.
7. **Bare values.** A bare value for a field (`{"role": "lead"}`) is shorthand for `{"role": {"$eq": "lead"}}` and MUST
   be a scalar (`string`, `number`, `boolean`). An object value for a field is always read as a condition object; an
   array value as a bare value is refused with `INPUT_INVALID`, reason `INVALID_VALUE` (callers use `$in` or
   `$contains`).
8. **Keys starting with `$`.** At the field level of a `where` object, the only valid keys starting with `$` are the
   logical operators `$and`, `$or` (each taking a non-empty array of `where` objects) and `$not` (taking a non-empty
   `where` object); any other key starting with `$` is refused with `INPUT_INVALID`, reason `OPERATOR_NOT_ALLOWED`,
   `expected` `["$and", "$or", "$not"]`. Any other unknown key at the field level is refused with `INPUT_INVALID`,
   reason `UNKNOWN_FIELD`, `expected` listing the collection's declared queryable field names. Inside a field's
   condition object, every key MUST be one of the field's declared comparison `operators`, and any other key is refused
   with `INPUT_INVALID`, reason `OPERATOR_NOT_ALLOWED`, `expected` listing the field's declared `operators`. A field
   path never starts with `$`.
9. **Caller authorisation.** Any filter condition the tool adds to enforce the authenticated caller's rights is joined
   with logical `and`; `where` narrows the result set and never widens it (ATIP-0007 2.1).

## 4. Counting against `limits`

`query.limits` is REQUIRED when `query` is declared and carries all four positive integer bounds: `depth`, `conditions`,
`listItems` and `maxLimit`. The tool checks `depth`, `listItems` and `conditions` on `where` (and each
`include.<relation>.where`) before reporting any `Input` schema validation error on `where`, so that a query exceeding
`depth`, `listItems` or `conditions` always answers `INPUT_TOO_LARGE` with reason `TOO_COMPLEX`, never `INPUT_INVALID`
(even though the unrolled `Where` schema in `Input` also bounds `depth` and `listItems`). Nothing is silently
truncated or clamped:

| Limit | What is counted | On violation |
|---|---|---|
| `conditions` | Every comparison operator applied to a field, with a bare scalar value counting as one `$eq` (`{"a": 1}` is `1`; `{"a": {"$gte": 1, "$lt": 5}}` is `2`). Logical operators (`$and`, `$or`, `$not`) add `0`. The count is summed across the top-level `where` and every `include.<relation>.where` in the request. | Refused with `INPUT_TOO_LARGE`, reason `TOO_COMPLEX`, `field` `"/where"` (or the `include.<relation>.where` pointer that exceeded the sum), `expected` `["<limits.conditions>"]`. |
| `depth` | The maximum number of logical operators (`$and`, `$or`, `$not`) along any path from the root of a `where` object to a field condition (a flat `where` with no logical operators has depth `0`; `{"$or": [{"$not": {"a": 1}}]}` has depth `2`). Each `include.<relation>.where` is counted separately against its target collection's `query.limits.depth`. | Refused with `INPUT_TOO_LARGE`, reason `TOO_COMPLEX`, `field` pointing to the `where` object (`"/where"` or `"/include/<relation>/where"`), `expected` `["<limits.depth>"]`. |
| `listItems` | The length of each `$in`, `$nin`, `$and` and `$or` array individually (against the `listItems` of the collection whose `where` holds that array). | Refused with `INPUT_TOO_LARGE`, reason `TOO_COMPLEX`, `field` pointing to the oversized array (`"/where/role/$in"`), `expected` `["<limits.listItems>"]`. |
| `maxLimit` | The value of the `limit` argument on the operation (and for a relation's `maxLimit`, the value of `include.<relation>.limit`). The derived `Input` schema carries `maxLimit` as `maximum` on `limit`. | Refused with `INPUT_INVALID`, reason `INVALID_VALUE`, `field` `"/limit"` (or `"/include/<relation>/limit"`), `expected` `["<maxLimit>"]`. |

## 5. `sort`

1. **Entries.** Each element of `sort` is a field path declared with `sortable: true` in `query.fields` (or `"id"`),
   with an optional leading `-` indicating descending order (`"-joinedAt"`, `"name"`). A field path not declared
   `sortable: true` (other than `"id"`) is refused with `INPUT_INVALID`, reason `SORT_NOT_ALLOWED`, `field`
   `"/sort/<index>"`, and `expected` listing the sortable field names (`id` included). A field with `repeatable: true`
   is never sortable.
2. **No duplicate fields.** A field path MAY appear at most once in `sort`, regardless of direction; a second appearance
   such as `["-joinedAt", "joinedAt"]` is refused with `INPUT_INVALID`, reason `INVALID_VALUE`, `field` `"/sort/1"`.
3. **Total order via `id`.** `"id"` is always sortable. When the final entry of the effective sort order is neither
   `"id"` nor `"-id"`, the tool appends `"id"` (ascending) so that keyset pagination order is total.
4. **Default sort.** When `sort` is omitted or `[]`, the tool uses `query.defaultSort` (followed by `"id"` if
   `defaultSort` does not end with `"id"` or `"-id"`).
5. **Missing values.** In ascending order, items where the sort field is absent (or `null`) sort after every item that
   has a value; in descending order (`-`), they sort before every item that has a value.
6. **CLI representation.** On the CLI (ATIP-0033 4), `--sort` declares `cli.commaList: true` and accepts
   comma-separated entries (`--sort=-joinedAt,name`, written joined with `=` when the first entry begins with `-`). A
   comma inside a bracketed field path key does not separate entries (ATIP-0029 1).

## 6. Layered `Where` schemas in `schemas`

1. To avoid exponential schema size and recursive `$ref`s, an operation that accepts `where` publishes its `where`
   schema in the `schemas` answer (ATIP-0022 6.1) as layered definitions in the `schemas` map, using only
   `#/schemas/<Name>` references:
   - `WhereField<k>` (for each field at zero-based index `k` in `query.fields`): let $V$ be the field's value schema,
     built from its `valueType`, `possibleValues` and `domain` exactly as ATIP-0019 3.1 builds an argument's
     value schema. The condition object schema for the field is a closed object schema (`type: "object"`,
     `minProperties: 1`, `additionalProperties: false`) with one property per declared operator in the field's
     `operators`, derived from section 2 rule 3:
     - `$eq`, `$ne`, `$lt`, `$lte`, `$gt`, `$gte`: $V$.
     - `$in`, `$nin`: `{type: "array", items: V, minItems: 1, maxItems: limits.listItems, uniqueItems: true}`.
     - `$exists`: `{type: "boolean"}`.
     - `$contains`: `{type: "string", minLength: 1}` on a non-repeatable `string` field; $V$ (the element's schema) on
       a `repeatable: true` field.
     - `$startsWith`: `{type: "string", minLength: 1}`.
     When `$eq` is among the field's `operators`, `WhereField<k>` is `{"anyOf": [V, <condition object schema>]}` (where
     the bare scalar branch is $V$); when `$eq` is not among `operators`, `WhereField<k>` is the closed condition object
     schema alone, with no `anyOf`.
   - `Where0`: a closed object schema (`type: "object"`, `additionalProperties: false`, and `minProperties: 1` whenever
     `limits.depth > 0`) with one property per field in `query.fields` referencing `#/schemas/WhereField<k>`, and no
     logical operators.
   - `Where<d>` (for each integer level `d` from `1` to `limits.depth`): a closed object schema (`type: "object"`,
     `additionalProperties: false`) with the field properties of `Where0` plus `"$and"`, `"$or"` (`type: "array"`,
     `minItems: 1`, `maxItems: limits.listItems`, `items: {"$ref": "#/schemas/Where<d-1>"}`) and `"$not"`
     (`{"$ref": "#/schemas/Where<d-1>"}`). Every level below the root (`Where<d>` for `d` from `0` to
     `limits.depth - 1`) carries `minProperties: 1` so that an empty nested `where` object is refused (section 3 rule 5);
     `Where<limits.depth>`, which `Where` references and only the root uses, does not carry `minProperties: 1` (section 3
     rule 4).
   - `Where`: `{"$ref": "#/schemas/Where<limits.depth>"}`.
2. In the operation's derived `Input` schema (ATIP-0019 3.1), the `where` property is
   `{"$ref": "#/schemas/Where"}` and the `include` property is `{"$ref": "#/schemas/Include"}`, with no `description` or
   other sibling of `$ref`.
3. Rule 3, the `Include` schema an operation that accepts `include` publishes, is ATIP-0032 3.
4. All schema names matching `Where`, `Where<d>`, `WhereField<k>`, `Include`, `WhereRelation<m>Level<d>` and
   `WhereRelation<m>Field<k>` are reserved in `schemas` for this derivation. Because fields and relations are indexed by
   their zero-based position rather than their path spelling, no two names can collide.

## 7. The query registry in the catalog

4. **Defaults, `in` values, domains and `query`.** Its first sentence is `ATIP-0020` 4.1. In a collection's `query` registry (sections 2 to 5 and `ATIP-0032` 2), each field's `name` is a valid
   ATIP-0029 1 path into the collection's item schema, its `operators` is a non-empty subset of the table of section 2 for its type,
   a `repeatable: true` field is not `sortable: true`, each entry of `defaultSort` names a `sortable: true` field (or
   `id`) with an optional `-` and no duplicate field, each relation in `relations` names a target `collection` in the
   catalog and an optional member of the collection's item schema, `maxLimit` on a relation is required when
   `many: true` and forbidden otherwise, `defaultLimit` (contract `2.1`) is allowed only when `many: true` and is a
   positive integer at most `maxLimit`, on `2.1` the target collection of every `many: true` relation offers
   `<target>.list`, and `limits` declares positive integers for `depth`, `conditions`, `listItems`
   and `maxLimit`.
