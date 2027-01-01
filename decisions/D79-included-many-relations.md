# D79. In 2.1, included `many: true` relations declare `defaultLimit`, sort deterministically, and report cuts in `meta.included`

Date: 2027-01-01 · Version: 2.1 (open) · Where: `spec/ATIP-0032-included-relations.md`, `spec/ATIP-0001-envelope.md`, `schema/envelope.schema.json`, `schema/catalog.schema.json`

In `2.0`, a `many: true` relation in `query.relations` declared only `maxLimit`. When a caller asked for
`include: {"owners": {}}` without `limit`, the contract did not state the default bound, did not define the order of
the embedded array, and had no signal telling the caller when more related items existed beyond the embedded preview or
how to fetch the rest. Every tool had to invent its own default, its own ordering, and its own way (or none at all) to
warn that an embedded list was incomplete.

What it settles:

- **Optional `defaultLimit` on `many: true` relations (ATIP-0032 2, 3).** A `2.1` tool MAY declare `defaultLimit`
  (positive integer, at most `maxLimit`, allowed only when `many: true`). When the caller omits
  `include.<relation>.limit`, the effective limit is `defaultLimit` if declared and `maxLimit` otherwise. The derived
  `Include` schema publishes `defaultLimit` as `default` on `limit` when declared. Declaring `defaultLimit` promotes a
  catalog to `2.1`.
- **Deterministic order without `include.<relation>.sort` (ATIP-0032 2.1).** Included `many: true` items are ordered by
  the target collection's `query.defaultSort` plus `"id"` ascending when `defaultSort` does not end with `"id"` or
  `"-id"` (ATIP-0031 5 rules 3 and 4), or `"id"` ascending when the target collection declares no `query`. Unlike
  OData 4.01 `$expand` `$orderby`, ATIP adds no per-relation `sort` option because a caller needing custom sort order
  queries `<target>.list` directly.
- **Target `<collection>.list` required on `2.1` (ATIP-0032 2.1, ATIP-0031 7).** On `2.1`, the target collection of
  every `many: true` relation MUST offer `<target>.list` in the catalog, guaranteeing every cut included relation has a
  standard destination for full listing.
- **`meta.included` reports cut arrays (ATIP-0032 2.2, 2.3, ATIP-0001 1.5).** On `2.1`, whenever an included
  `many: true` relation array has more matching items than its effective limit, the embedded array carries exactly the
  effective limit of items and `meta.included` carries `{path, total?, next}` in data record order then
  `query.relations` order:
  - `path` is an RFC 6901 JSON Pointer into `data` resolving to the cut array.
  - `total` (OPTIONAL) is the exact total count of matching related items when known, strictly greater than the embedded
    array's length. No `returned` member is included because the array's length in `data` already states it.
  - `next` is a runnable `ATIP-0021` step calling `<target>.list` for the parent record's matching items (preserving any
    `include.<relation>.where` filter) without `cursor` or `limit`.
  - When no included array is cut, `meta.included` is omitted. Cut included relations use `meta.included`, never
    `meta.truncated` (ATIP-0028 1.3).
- **`2.0` stays byte-compatible.** A tool declaring `2.0` MUST NOT declare `defaultLimit` or emit `meta.included`.

Set aside:

- **Nested cursors inside `include` or `cursor` inside `meta.included[].next`.** Following Google AIP-158's
  single-level pagination and JSON:API 1.1's separation of compound documents from full collection reads, an included
  relation is a bounded preview; full pagination lives on `<target>.list` with `meta.page.nextCursor`.
- **A `returned` field on `meta.included[]` entries.** Unlike `meta.page.returned` or `meta.truncated.kept` (which may
  count bytes), `meta.included[].path` always points to a JSON array in `data` whose length is already exact.
- **Reusing `meta.truncated` for included relation cuts.** `meta.truncated` signals a transport or size cut (`bytes`,
  `maxBytes`) paired with `meta.next`; included relation limits are logical per-record query previews with one
  per-path `<target>.list` step.
