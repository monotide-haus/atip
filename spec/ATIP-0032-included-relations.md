---
id: ATIP-0032
title: Included relations
status: candidate
requirement: optional
binds: [tool, caller]
wire: atip/2
depends: [ATIP-0031@1.1, ATIP-0030@2.2]
registers: [reasons, reserved-arguments]
conformance: spec/coverage.json
implemented-in: [packages/atip, crates/atip]
x-level: L1
revisions:
  - {rev: "1.0", date: "2026-12-03", class: major, author: atip-COL, reviewer: Spec2Review, summary: "first numbered draft: how a caller asks for related items inside each item, moved from the core and Annex Q without a change of rule"}
  - {rev: "1.1", date: "2026-12-23", class: minor, author: atip-COL, reviewer: CloseReview, status: candidate, summary: "candidate: every MUST names its check in `spec/coverage.json`, or the reason why no program can judge it"}
---

# ATIP-0032: Included relations

This specification defines, in the `atip/2` contract, how a caller asks for related items inside each item: `include`, the relations a collection declares, and their projection.

The key words MUST, MUST NOT, REQUIRED, SHOULD, SHOULD NOT, RECOMMENDED, MAY and OPTIONAL are to be read as in BCP 14 (RFC 2119, RFC 8174) when, and only when, they appear in all capitals.

## 1. The `include` argument

`include` is one of the reserved arguments of the query profile (`ATIP-0031` 1.1).

1.1. `include`: an object `{"<relation>": {"fields"?, "where"?, "limit"?}}` requesting related items one level deep from
relations declared in `query.relations`.

## 2. `include` and field selection

Each entry in `query.relations` declares `{name, collection, many?, maxLimit?, fields?}`: `name` is the member of the
collection's item that holds the related item(s); `collection` is the target collection in the catalog; `many` (boolean,
default `false`) states whether the member is an array of target items (`true`) or a single nullable target item
(`false`); `maxLimit` (positive integer, REQUIRED when `many: true` and forbidden when `many` is `false` or omitted,
with no default) bounds `include.<relation>.limit`; and `fields` (optional array of ATIP-0029 1 paths into the target
collection's item) narrows the selectable paths on that relation and serves as the default selection when
`include.<relation>.fields` is omitted. In the item's JSON Schema, each relation member is optional (not in `required`).

1. **Presence of relations.** A relation member named in the request's `include` object is present in each returned item
   regardless of what the top-level `fields` argument selects. A relation member not named in `include` is absent from
   each returned item, even if the top-level `fields` argument names it.
2. **Relation field selection.** `include.<relation>.fields` is an array of ATIP-0029 1 field paths into the target
   collection's item, restricted to the relation's declared `fields` when the relation declares `fields` (and otherwise
   to the target collection's selectable paths). When the request omits `include.<relation>.fields`, the effective
   selection for the relation is the relation's declared `fields` (or no selection when the relation declares none). An
   unknown or disallowed path in `include.<relation>.fields` is refused with `INPUT_INVALID`, reason `INVALID_VALUE`,
   `field` `"/include/<relation>/fields/<index>"`, and `expected` listing the selectable paths for that relation.
3. **Two independent scopes of projection and kept paths (ATIP-0030 4 rule 1).** The top level of the
   output is projected if and only if the request gives `fields` or the output declares `fields.default`. Each relation
   named in `include` is projected if and only if it has an effective field selection (`include.<relation>.fields` or
   the relation's declared `fields`):
   - If the relation has an effective field selection, its kept paths are each selected path and each `keep` path of the
     target collection, prefixed by `<relation>[].` when `many: true` or `<relation>.` when `many: false`
     (`owners[].id`, `owners[].name`, or `owner.id`, `owner.name`). The relation member itself is then a proper ancestor
     of kept paths rather than a kept path, so by ATIP-0030 4 rule 3 each related item keeps only its present members.
   - If the relation has no effective field selection, each related item is kept whole; when the top level is projected,
     the relation path itself (`owners` or `owner`) is added to the kept paths (ATIP-0030 4 rule 2).
   - When a relation has an effective selection and there is **no** top-level selection (neither `fields` nor
     `outputs[].fields.default`), every member outside the included relations stays as it is (selectable or not), and
     only the relation's items are projected.
4. **Projected schema (ATIP-0030 5).** With no top-level selection, the output schema is unchanged except
   at the occurrences of the projected relation's item `$ref`. At each occurrence of the relation's item `$ref` in the
   output schema, when the relation has an effective selection, the projected schema for that relation member is the
   target collection's item schema projected by the relation's effective selection under ATIP-0030 4 and 5 (reducing `required`
   in every object cut node at or below the related item to the members present). This projection is applied per
   occurrence of the relation, so the target item schema referenced elsewhere is unaffected. When the relation has no
   effective selection, the unprojected target item schema applies.
5. **Cut nodes.** For an output whose collection declares `query.relations`, the output's declared paths include, for
   each relation, the target collection's selectable paths under `<relation>[]` (or `<relation>`), making the relation
   member and the target item schema cut nodes of the output (ATIP-0030 5).
6. **`meta.fields` and how a caller reads it (ATIP-0030 4 rule 5).** `meta.fields` lists the paths that
   were kept by whichever projections ran, ordered within each scope as ATIP-0030 4 rule 5 defines:
   - When both the top level and a relation are projected, `meta.fields` lists the top-level kept paths (ordered by ATIP-0030 4
     rule 5 against the output's `keep` and `paths`), followed by each included relation's kept paths (in
     `query.relations` order, and within each relation ordered by ATIP-0030 4 rule 5 against the target collection's `keep` and
     `paths`; or the relation's path alone for an included relation without a selection), each path once.
   - When a relation has an effective selection and there is no top-level selection, `meta.fields` lists only the
     projected relation's kept paths under the relation's path (`owners[].id`, `owners[].name`), and nothing for the
     top level.
   - Whether the top level was projected is **not** read from `meta.fields`: it follows from the request (`fields`
     given) and the catalog (`outputs[].fields.default` declared). A path under a relation's path scopes that relation,
     and `meta.fields` alone does not say which projections ran. A caller that validates `data` builds the projected
     schema from its own `fields` and the catalog's `default` together with the effective relation selections, never
     from the shape of `meta.fields`.
7. **Relation `where` and `limit`.** `include.<relation>.where` and `include.<relation>.limit` are allowed only when the
   relation is declared with `many: true` (and `where` only when the target collection declares `query`). Passing
   `where` or `limit` on a relation where `many` is `false` (or `where` when the target collection has no `query`) is
   refused with `INPUT_INVALID`, reason `INVALID_VALUE`, `field` `"/include/<relation>/where"` or
   `"/include/<relation>/limit"`, `expected` `["fields"]`. There is no pagination cursor inside an included relation.
8. **Undeclared relations, rights and depth.** A key in `include` that is not in `query.relations` is refused with
   `INPUT_INVALID`, reason `RELATION_NOT_ALLOWED`, `field` `"/include/<key>"`, `expected` listing the declared relation
   names. Caller authorisation filters apply to included items just as to top-level items (ATIP-0031 3 rule 9). `include` is one
   level deep: a related item's options object takes only `fields`, `where` and `limit`, never a nested `include`.

## 3. The layered `Include` schema in `schemas`

The layered schemas of a query are derived by four rules, of which rules 1, 2 and 4 are ATIP-0031 6 and rule 3 is
this section.

3. An operation that accepts `include` publishes `Include` in `schemas` the same way: a closed object schema
   (`type: "object"`, `additionalProperties: false`) with one property per relation at zero-based index `m` in
   `query.relations`. For relation `m`, the property schema is a closed object (`type: "object"`,
   `additionalProperties: false`) with no `required` (so `include: {"owners": {}}` is valid and includes the relation
   with its defaults) and these properties:
   - `fields`: the schema the reserved argument `fields` has in `Input` (`{type: "array", items: {type: "string"}}`,
     ATIP-0019 3.1, 4.1). The selectable paths of the relation are enforced by the tool (section 2 rule 2) and are
     not published in the schema.
   - `where`: `{"$ref": "#/schemas/WhereRelation<m>Level<target.limits.depth>"}`, present only when relation `m` has
     `many: true` and its target collection declares `query`. When present, the target collection's field conditions and
     levels are published in `schemas` under the reserved names `WhereRelation<m>Field<k>` (for target field index `k`)
     and `WhereRelation<m>Level<d>` (for `d` from `0` to the target collection's `limits.depth`), built by ATIP-0031 6 rule 1
     (with `minProperties: 1` on `WhereRelation<m>Level<d>` for `d` from `0` to `target.limits.depth - 1`, and omitted
     on `WhereRelation<m>Level<target.limits.depth>`).
   - `limit`: `{type: "integer", minimum: 1, maximum: <the relation's maxLimit>}`, present only when relation `m` has
     `many: true`.

## 4. Relations in the projected schema

4.1. Whether or not the top level is projected (`ATIP-0030` 5), for each relation named in `include` that has an effective field selection (section 2 rule 4), the same projection applies per occurrence of the relation's item `$ref` in the output schema, reducing `required` in every object cut node at or below the related item to the members present in that relation's selection without altering the target item schema where referenced elsewhere.

4.2. The cut nodes of an output (`ATIP-0030` 5) include, for each declared relation of the collection (section 2 rule 5), the relation member and the target collection's item schema and cut nodes.
