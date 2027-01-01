---
id: ATIP-0021
title: Steps
status: candidate
requirement: mandatory
binds: [tool, caller]
wire: atip/2
depends: [ATIP-0019@4.1, ATIP-0006@2.1]
registers: [meta-members]
conformance: spec/coverage.json
implemented-in: [packages/atip, crates/atip]
x-level: L1
revisions:
  - {rev: "1.0", date: "2026-12-03", class: major, author: atip-COL, reviewer: Spec2Review, summary: "first numbered draft: steps in `meta.next` and hints in `error.hint`, moved from the core without a change of rule"}
  - {rev: "1.1", date: "2026-12-23", class: minor, author: atip-COL, reviewer: BriefReview, summary: "2.1: a binding may except the hint of a refusal it makes before the arguments are read"}
  - {rev: "1.2", date: "2026-12-23", class: minor, author: atip-COL, reviewer: CloseReview, status: candidate, summary: "candidate: every MUST names its check in `spec/coverage.json`, or the reason why no program can judge it"}
  - {rev: "1.3", date: "2027-01-01", class: minor, author: atip-COL, reviewer: IncludedRelationsReview, status: candidate, decision: decisions/D79-included-many-relations.md, summary: "1.1 and 3.1: `meta.included[].next` (ATIP-0032 2.3) uses the same runnable step shape and transport-neutrality rules"}
---

# ATIP-0021: Steps

This specification defines, in the `atip/2` contract, how an answer names a runnable follow-up, free of any transport: steps in `meta.next` and hints in `error.hint`.

The key words MUST, MUST NOT, REQUIRED, SHOULD, SHOULD NOT, RECOMMENDED, MAY and OPTIONAL are to be read as in BCP 14 (RFC 2119, RFC 8174) when, and only when, they appear in all capitals.

Shape: `schema/step.schema.json`.

## 1. Steps (`meta.next`)

1.1. **Steps (`meta.next`).** `meta.next` is an array of runnable **steps**, ordered best first, on success or failure:

```json
{
  "operation": "members.prune",
  "arguments": {
    "before": "2020-01-01",
    "commit": true,
    "planDigest": "sha256:9f2c8b1e4a0d7f6c3b5a1e9d8c7b6a5f4e3d2c1b0a9f8e7d6c5b4a3f2e1d0c9b"
  },
  "reason": "commit the previewed plan"
}
```

- `operation` (REQUIRED): the target operation id in the catalog (ATIP-0018 1.1).
- `arguments` (REQUIRED): an input document object (ATIP-0019 1.1; `{}` when no arguments are passed).
- `reason` (OPTIONAL): one short description of why to run this step.

Every step in `meta.next` (and every `next` step in `meta.included`, ATIP-0032 2.3) MUST resolve to an operation in the catalog and its `arguments` MUST validate against that
operation's `Input` schema, the dot-segment and R2 rules on `id` and `parent` (ATIP-0018 1.4), the query profile rules of
ATIP-0031 and ATIP-0032, and `constraints` so that a caller can execute it as it stands without filling placeholders.

## 2. Hints (`error.hint`)

2.1. **Hints (`error.hint`).** `error.hint` is a closed union (`schema/error.schema.json`): either `{text}` (prose
only) or `{operation, arguments?, missing?, text?}` (a recovery step):

- `text` (REQUIRED when `operation` is absent; OPTIONAL when `operation` is present): one sentence of guidance for a
  reader.
- `operation` (REQUIRED in the step branch): a suggested recovery operation id in the catalog.
- `arguments` (OPTIONAL, step branch only): input document of known arguments for `operation`.
- `missing` (OPTIONAL, step branch only): non-empty array of unique argument names declared by `operation` that the tool
  could not fill. No name in `missing` may also appear in `arguments`, and the union of keys in `arguments` and names in
  `missing` MUST cover every `required` argument of `operation`.

A caller MUST NOT automatically execute a `hint` that has `missing` (and a step in `meta.next` never has `missing`).
Once the caller supplies a valid value for every argument named in `missing`, `{operation, arguments}` validates
against the target operation's `Input` schema. A binding MAY except the hint of a refusal it makes before the arguments
are read.

## 3. Transport neutrality

3.1. **Transport neutrality.** Neither `meta.next`, `meta.included[].next`, nor `error.hint` ever contains a shell command line, a URL or a
transport-specific invocation string. Each binding defines the mechanical rule for rendering `{operation, arguments}`
into a transport request from the catalog (ATIP-0034 4, ATIP-0037 4,
ATIP-0040 2). A step or hint MUST NOT contain secrets or unvalidated text from other people or systems
(ATIP-0006 1.1, 1.2).
