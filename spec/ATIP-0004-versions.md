---
id: ATIP-0004
title: Versions
status: candidate
requirement: mandatory
binds: [tool, caller]
wire: atip/2
depends: [ATIP-0001@3.1]
registers: [unknown-values]
conformance: spec/coverage.json
implemented-in: [packages/atip, crates/atip]
x-level: L0
revisions:
  - {rev: "1.0", date: "2026-12-03", class: major, author: atip-COL, reviewer: Spec2Review, summary: "first numbered draft: versions, moved from the core without a change of rule"}
  - {rev: "2.0", date: "2026-12-03", class: major, author: atip-COL, reviewer: Spec2Review, decision: decisions/D60-minor-is-a-list-of-revisions.md, summary: "a minor of atip/2 is a fixed list of specification revisions; a closed list is written in the specification, an open one is generated into spec/MINORS.md"}
  - {rev: "3.0", date: "2026-12-03", class: major, author: atip-COL, reviewer: Spec2Review, decision: decisions/D62-no-patch-number.md, summary: "a contract version is MAJOR.MINOR: the patch number and its bullet are removed; an editorial change changes no minor"}
  - {rev: "3.1", date: "2026-12-05", class: minor, author: atip-COL, reviewer: Pr86Review, summary: "2.5.1: the site serves a copy of each published schema at its $id, and no client depends on it; the derived OpenAPI document (ATIP-0052) carries the contract's schemas it names as components, a client-generation view beside the published schemas (issue #83)"}
  - {rev: "3.2", date: "2026-12-23", class: minor, author: atip-COL, reviewer: CloseReview, status: candidate, summary: "2.1: a minor may correct a sentence that contradicts another or that no tool can meet; 5.2: the text of a closed minor is at its tag; 5.3: the minor `2.0` is closed; candidate"}
---

# ATIP-0004: Versions

This specification defines what the contract id, the declared minor, `toolVersion`, `surface` and `schemaVersion` mean in the `atip/2` contract, what a tool may emit beyond its minor, and how the published schemas are identified.

The key words MUST, MUST NOT, REQUIRED, SHOULD, SHOULD NOT, RECOMMENDED, MAY and OPTIONAL are to be read as in BCP 14 (RFC 2119, RFC 8174) when, and only when, they appear in all capitals.

## 1. Normative sources

1.1. **Normative sources.** The JSON Schemas in `schema/` are normative for wire shapes, and the specifications of `atip/2` do not
restate every keyword they contain; the annexes (`spec/annex-fields.md`, `spec/annex-domains.md`,
`spec/annex-design.md`, `spec/annex-query.md`) and the binding documents are normative where a specification of `atip/2` refers to
them. Where prose and a schema disagree, the schema wins for shape and the prose for behaviour.

## 2. Versions

2.1. **Classes of change.** `atip/2` names the major contract; a contract version is `MAJOR.MINOR`. A minor of
`atip/2` (`2.0`, `2.1`) is a fixed list of specification revisions: the list names each specification at a revision,
written `<ID>@<revision>` as `ATIP-0000` 3.2 writes a dependency. A tool declares the minor (2.4), never the list; section 5
says where the lists are kept.

- A **MINOR** (`2.1`, `2.2`) only adds OPTIONAL members, reserved arguments, kinds, conditions or listed string values,
  SHOULD or MAY rules, and MUST rules that bind only documents declaring that minor. It may also correct a sentence that
  contradicts another of the minor before it, or that no tool can meet, when every tool that passes the checks of that
  minor passes them still.
- A **MAJOR** (`atip/3`) removes or renames a member, reserved argument, core code or kind, changes an existing
  meaning (but for such a correction), changes an HTTP method or status mapping, or adds a MUST rule that an existing conforming tool can fail.

The list of a minor differs from the list of the minor before it only by revisions whose changes are those the
**MINOR** bullet allows; a change the **MAJOR** bullet names cannot enter any minor of `atip/2`. A change that alters no rule
is editorial (`ATIP-0000` 6.2): it changes no revision of a specification, so it changes no list and no minor.

2.2. **`toolVersion`, `surface` and `schemaVersion`.** `meta.toolVersion` is informational and implies nothing about
contract compatibility. `tree.surface` (`"v1"`, ATIP-0022 3.1) is the tool's surface version segment on HTTP; a change of
operation meaning in a tool is a new operation name and a clean cutover (2.3). Every operation output has its own
`schemaVersion` `<major>.<minor>`: adding an optional output member bumps the minor, removing or changing a member bumps
the major. A caller accepts unknown members within a major `schemaVersion` it knows and refuses an unknown major.

2.3. **Clean cutovers.** Removing or renaming a collection, operation, argument, error code, warning code or reason in
a tool is a breaking change to that tool's surface: the old name is not kept as an alias (4.1). A name is never reused with another meaning.

2.4. **Declaring the minor.** `meta.contract` is `"atip/2"` and `meta.contractVersion` is the minor the tool implements
(`"2.0"`), required on every envelope and stream `start` item. One build of a tool declares one contract and one minor
across every binding it serves, and emits nothing defined only in a later minor.

2.5. **Published schemas.** The normative JSON Schemas for `atip/2` use JSON Schema draft 2020-12 with `$id` URLs under
`https://atip.chorok.dev/2/` (`schema/<name>.schema.json`). They are closed (`additionalProperties: false`) for checking
tools; a caller that validates responses at run time reads them open (`additionalProperties: false` dropped and unknown
listed strings handled as ATIP-0005 1.1 says).

2.5.1. An `$id` is an identifier, not a location, and a client MUST NOT need to dereference one. The project's site
serves a copy of each published schema at its `$id` (`https://atip.chorok.dev/2/<name>.schema.json`, D55); that is a
convenience, and nothing in the contract depends on it. A `$ref` to a published `$id`
(`https://atip.chorok.dev/2/catalog.schema.json#/$defs/data`) names that schema; a client resolves it from the copy of
`schema/` that ships with its implementation of this contract version. A schema a tool references by any other `$id` is
embedded in the `schemas` answer that references it (ATIP-0022 6.1). The derived OpenAPI document (ATIP-0052 1.1 item 5)
is the document for clients that are no implementation of this contract: it carries a copy of each schema of the
contract it names, in a typed profile, in place of a `$ref` to its `$id`. That copy is a view for generating clients; the
published schemas are what a validator reads.

## 3. Extension members

3.1. **Extension members (`x-`).** Members matching `^x-[a-z][a-z0-9-]*$` MAY appear in
`meta`, `error`, error details, steps, registry entries, catalog documents and guide documents. Any such name is allowed
(`x-request-id`); `x-<tool>`, named after the tool, is the recommended name for data that belongs to that tool alone. A
tool MUST NOT emit any other member not defined by its declared minor, and callers ignore unknown members (ATIP-0005 1.1).

## 4. Clean cutovers

4.1. **Clean cutovers.** A renamed or removed collection, operation or argument is not kept as an alias; a removed
spelling MAY be recognised only to refuse it (`OPERATION_NOT_FOUND` or `INPUT_INVALID`) with the replacement as
`hint`.

## 5. The minors of `atip/2`

5.1. The list of a minor names the specifications of `atip/2` that the minor contains, each at the revision the minor
fixes (2.1). `ATIP-0000` is not in a list: its `wire` is `none`, so it is the grammar of the specifications and no part of
the contract.

5.2. A minor is closed by a revision of this specification that writes its list in this section; a closed list never
changes. Until then the minor is open: its list is generated from the headers of the specifications in `spec/MINORS.md`,
changes as they are numbered and revised, and binds no one. A later revision edits a specification in place (`ATIP-0000`
6.3), so the commit that closes a minor is tagged `v` and the minor, `v2.0`: the text of the minor is the text at its tag.

5.3. **The list of `2.0`.**

| Specification | Revision |
| --- | --- |
| `ATIP-0001` | 3.1 |
| `ATIP-0002` | 4.1 |
| `ATIP-0003` | 1.1 |
| `ATIP-0004` | 3.2 |
| `ATIP-0005` | 1.2 |
| `ATIP-0006` | 2.1 |
| `ATIP-0007` | 1.2 |
| `ATIP-0008` | 2.1 |
| `ATIP-0009` | 2.1 |
| `ATIP-0010` | 1.1 |
| `ATIP-0011` | 1.1 |
| `ATIP-0012` | 2.1 |
| `ATIP-0013` | 2.1 |
| `ATIP-0014` | 2.2 |
| `ATIP-0015` | 2.2 |
| `ATIP-0016` | 1.1 |
| `ATIP-0017` | 1.3 |
| `ATIP-0018` | 3.1 |
| `ATIP-0019` | 4.1 |
| `ATIP-0020` | 1.1 |
| `ATIP-0021` | 1.2 |
| `ATIP-0022` | 1.2 |
| `ATIP-0023` | 1.1 |
| `ATIP-0024` | 2.1 |
| `ATIP-0025` | 1.2 |
| `ATIP-0026` | 1.1 |
| `ATIP-0027` | 2.1 |
| `ATIP-0028` | 2.2 |
| `ATIP-0029` | 1.1 |
| `ATIP-0030` | 2.2 |
| `ATIP-0031` | 1.1 |
| `ATIP-0032` | 1.1 |
| `ATIP-0033` | 3.1 |
| `ATIP-0034` | 3.1 |
| `ATIP-0035` | 3.1 |
| `ATIP-0036` | 1.1 |
| `ATIP-0037` | 4.1 |
| `ATIP-0038` | 3.4 |
| `ATIP-0039` | 2.1 |
| `ATIP-0040` | 3.1 |
| `ATIP-0041` | 3.1 |
| `ATIP-0042` | 1.1 |
| `ATIP-0043` | 5.1 |
| `ATIP-0044` | 1.1 |
| `ATIP-0045` | 1.3 |
| `ATIP-0046` | 1.1 |
| `ATIP-0047` | 5.1 |
| `ATIP-0048` | 1.1 |
| `ATIP-0049` | 1.1 |
| `ATIP-0050` | 2.1 |
| `ATIP-0051` | 1.1 |
| `ATIP-0052` | 3.2 |
| `ATIP-0053` | 1.1 |
| `ATIP-0054` | 1.1 |
| `ATIP-0055` | 1.1 |
