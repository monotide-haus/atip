---
id: ATIP-0030
title: Field selection
status: candidate
requirement: optional
binds: [tool]
wire: atip/2
depends: [ATIP-0029@1.1, ATIP-0022@2.0]
registers: [catalog-rules, meta-members, reserved-arguments]
conformance: spec/coverage.json
implemented-in: [packages/atip, crates/atip]
x-level: L1
revisions:
  - {rev: "1.0", date: "2026-12-03", class: major, author: atip-COL, reviewer: Spec2Review, summary: "first numbered draft: how a caller selects the members of `data` it wants and how the tool projects them, moved from the core and Annexes F and S without a change of rule; the clauses on relations of F4 rules 1 and 5, which `ATIP-0032` 2 states in its rules 1, 3 and 6, are dropped, and the two of F5 are in `ATIP-0032` 4"}
  - {rev: "2.0", date: "2026-12-23", class: major, author: atip-COL, reviewer: BriefReview, summary: "6: the rule on a batch input, which selects the batch output and reads `fields` against it, moved to `ATIP-0047` 2.4"}
  - {rev: "2.1", date: "2026-12-23", class: minor, author: atip-COL, reviewer: CoverageReview, summary: "6: what a requested path answers when only the answer shows which of several outputs the request selected"}
  - {rev: "2.2", date: "2026-12-23", class: minor, author: atip-COL, reviewer: CloseReview, status: candidate, summary: "candidate: every MUST names its check in `spec/coverage.json`, or the reason why no program can judge it"}
---

# ATIP-0030: Field selection

This specification defines, in the `atip/2` contract, how a caller selects the members of `data` it wants, how the tool projects them, and the schema the projection validates against.

The key words MUST, MUST NOT, REQUIRED, SHOULD, SHOULD NOT, RECOMMENDED, MAY and OPTIONAL are to be read as in BCP 14 (RFC 2119, RFC 8174) when, and only when, they appear in all capitals.

## 1. Field selection (`fields`)

1.1. An operation whose output declares `fields` (`{records, paths, keep?, default?}`, ATIP-0022 5.3; on a `list` output, `records`
is `"/items"`) accepts the reserved control argument `fields` (an array of field path strings; on the CLI
`--fields a,b.c`, ATIP-0033 4; on HTTP `?fields=a,b.c`, ATIP-0037 3). The response keeps
the selected paths and the declaration's `keep` paths (or `default` and `keep` when `fields` is not given and `default`
is declared), together with any paths from relations named in `include` (ATIP-0032 2), lists the kept paths
in `meta.fields`, and validates against the projected schema. Field path syntax is defined in `ATIP-0029` 1; record pointers, map-key selection, projection rules and the projectable cut-node schema profile are defined in sections 2 to 5.
An unknown field path is refused with `INPUT_INVALID`, `field` `"/fields"` (or `"/fields/<index>"`), `expected` the
selectable paths.

## 2. Records

The records are the values at `fields.records`, an RFC 6901 pointer into `data` (decoded as RFC 6901 says) through
object members only; `""` when `data` is the record. When the value there is an array, each element is a record.

## 3. Map keys

A declared path whose schema is a *map* (an object schema whose `additionalProperties` is a schema, `true` included,
and whose `properties` is absent or empty) also makes each of its keys selectable, one key deep, except a key that
contains U+0000: `attributes.region`, `attributes["http.status-code"]`. The map is the schema the declared path
names: `labels` declared as an array of maps selects keys through `labels[]` (`labels[].region`). A key the record
does not have is absent from the projection. The map's schema is a cut node (section 5).

## 4. Projection

For each record:

1. **Two independent scopes of projection.** The top level of the output is projected if and only if the request gives
   `fields` or the output declares `fields.default`. Each included relation (ATIP-0032 2) is projected if
   and only if that relation has an effective field selection (`include.<relation>.fields` or the relation's declared
   `fields`).
   - When the top level is projected, the top-level kept paths are the selected paths (`fields`, or `fields.default`
     when `fields` is absent) plus the declaration's `keep` paths.
2. A kept path *covers* a member when the member's path equals or extends it. Within each active projection scope, a
   member is present exactly when a kept path covers it or when it is a proper ancestor of a kept path. A covered member
   is kept whole.
3. An ancestor that is not covered keeps only its members present by rule 2; an array on the way keeps every element,
   each projected the same way; a `null` ancestor stays `null`.
4. A present member appears whenever the unprojected record has it; a member that is not present is absent.
5. **`meta.fields`.** Whenever at least one projection ran (top-level or relation), `meta.fields` lists the paths that
   were kept by whichever projections ran. Within the top-level scope, the kept paths are ordered as follows:
   - first the `keep` paths, in the order `keep` lists them;
   - then each selected path, placed by the position in `paths` of the declared entry it equals or extends (a map key
     such as `attributes.region` or `attributes["http.status-code"]` takes the place of its declared map `attributes`,
     section 3 and ATIP-0029 1);
   - several selected paths under one declared entry keep the order of the request (or of `default`);
   - each path once (a path that is both in `keep` and selected appears at its `keep` position).
6. An unknown path is refused with `INPUT_INVALID` (or the tool's registered finer code, ATIP-0002 4.2),
   `field` `/fields` (or `/fields/<index>` for the offending element), `expected` the selectable paths.

## 5. The projected schema

When the top level is projected (`fields` given or `fields.default` declared), the projected `data` validates against
the output schema with one change at the top level: in every object cut node at or below the record, `required` is
reduced to the members present by section 4 rule 2 (above the record nothing is removed). When the top level is not projected,
the output schema outside the included relations is unchanged.

The *cut nodes* of an output are the schemas from its root schema to every selectable field: the root; the schemas
`fields.records` goes through and the one it reaches; the record schema; every schema of a proper ancestor of a
declared path; and a declared map. Each is reached through `$ref`, a null-admitting
union and, for an array, `items`.

Every cut node MUST be **projectable**, so that a projection of a valid value is always valid:

- an object schema with `type` `"object"` (or `["object","null"]`), using only `properties`, `required`,
  `additionalProperties` and annotations (`title`, `description`, `default`, `examples`, `deprecated`, `readOnly`,
  `writeOnly`, `$comment`); or an array schema with `type` `"array"` (or with `"null"`), using only `items`,
  `minItems`, `maxItems` and annotations; never a boolean schema;
- or only a `$ref` to a schema in `schemas`, itself a cut node; or only an `anyOf` of exactly two branches, one of
  them `{"type": "null"}` and the other a cut node; each with annotations.

Every other schema (a leaf, a member kept whole, a member outside every declared path) is unrestricted.

## 6. Outputs of several shapes

Selection is declared per output: an operation whose answer takes one of two shapes declares two report outputs, each
with its own `fields`, and `fields` is read against the output the request selects. Where only the answer shows which
output that is, a requested path that no output selects is refused before the operation runs. A path that only another
output selects is refused once the answer is known, if the request made no effect; after an effect the answer is whole and
carries no `meta.fields`. An answer of an output that declares no `fields` is whole, whatever the request named. An output whose root or record
schema is a union other than the nullable form of section 5 declares no `fields`.

## 7. Field selection in the catalog

10. **Field selection (`fields`).** An output's `fields` is consistent: its cut nodes (including any declared relations
    in `query.relations`) are projectable (section 5, ATIP-0032 2); `records` is `""` (or
    `"/items"` on a `list` output) or leads through declared object members; `default` ⊆ `paths`; `keep` and `paths`
    are disjoint; every path names a declared member and goes through arrays only with `[]`.
