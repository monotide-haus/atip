---
id: ATIP-0035
title: CLI help and discovery
status: candidate
requirement: mandatory
binds: [tool]
wire: atip/2
depends: [ATIP-0033@3.1, ATIP-0021@1.2, ATIP-0046@1.1]
registers: [cli-flags]
conformance: spec/coverage.json
implemented-in: [packages/atip, crates/atip]
x-level: L1
revisions:
  - {rev: "1.0", date: "2026-12-03", class: major, author: atip-COL, reviewer: Spec2Review, summary: "first numbered draft: what `--help` and `--version` do and how the command line points an agent at `schema` and at the guides, moved from the CLI binding without a change of rule"}
  - {rev: "2.0", date: "2026-12-05", class: major, author: atip-COL, reviewer: Spec2Review, decision: decisions/D63-level-is-per-sentence.md, summary: "what `skills get` and `skills list` print, and that a fenced command line of a guide parses, say \"At L2\": the guide is of level L2"}
  - {rev: "3.0", date: "2026-12-23", class: major, author: atip-COL, reviewer: CoverageReview, summary: "1.3: that help names no `schema` the tool lacks binds at L0; at L1 every tool has `schema`"}
  - {rev: "3.1", date: "2026-12-23", class: minor, author: atip-COL, reviewer: CloseReview, status: candidate, summary: "candidate: every MUST names its check in `spec/coverage.json`, or the reason why no program can judge it"}
  - {rev: "3.2", date: "2026-12-29", class: minor, author: atip-COL, reviewer: GroupsReview, status: candidate, summary: "1.4: the help of an operation SHOULD tell required arguments from optional ones and show an example; the root help SHOULD list the groups"}
  - {rev: "3.3", date: "2026-12-29", class: minor, author: atip-COL, reviewer: HelpBudgetReview, status: candidate, decision: decisions/D76-root-help-length.md, summary: "1.5: the root `--help` of a tool that declares `2.1` prints at most 10,000 characters; that of a tool that declares `2.0` SHOULD keep to it"}
---

# ATIP-0035: CLI help and discovery

This specification defines, in the `atip/2` contract, what `--help` and `--version` do on a command line, and how the command line points an agent at `schema` and at the guides.

The key words MUST, MUST NOT, REQUIRED, SHOULD, SHOULD NOT, RECOMMENDED, MAY and OPTIONAL are to be read as in BCP 14 (RFC 2119, RFC 8174) when, and only when, they appear in all capitals.

## 1. `--help` and `--version`

1.1. `--help` (and `-h`) and `--version` (and `-V`) print human-readable text on stdout and exit 0; that text is not
part of the JSON protocol, and `--version` SHOULD print `<tool> <version>`.

1.2. The machine-readable self-description is `schema`, never `--help`. When `--help` is passed together with
`--json`, the tool MUST resolve the command words first (so an unknown command word still refuses with
`OPERATION_NOT_FOUND`) and then refuse with `INPUT_INVALID` (exit 2), `field` `""`, and `hint` pointing to `schema` for
that operation or collection (`{"text": "use schema for machine-readable self-description", "operation": "schema",
"arguments": {"operation": "<id>"}}`, `{"operation": "schema", "arguments": {"collection": "<name>"}}`, or
`{"operation": "schema"}` at the root). Passing `--version` with `--json` is refused the same way after resolving
command words, with `INPUT_INVALID` (exit 2), `field` `""`, and `hint.text` directing the caller to `<tool> --version`
or `meta.toolVersion`.

1.3. **Agent discovery pointer in `--help`.** At L1, the first line of the root `--help` output MUST name
`<tool> schema --json` (and every subcommand `--help` SHOULD). At L0, a tool that does not implement `schema` MUST NOT
name `<tool> schema --json` in that line. At L2, that first line of the root `--help` output MUST also name `<tool> skills list` and
`<tool> skills get <ID>`.

1.4. **Arguments and groups in `--help`.** The `--help` of an operation SHOULD tell its required arguments from its
optional ones, and SHOULD show the first of its `examples` (ATIP-0022 5.1) as one whole command line. The root `--help`
of a tool that declares `groups` (ATIP-0022 3.1) SHOULD list the groups.

1.5. **Length of the root `--help`.** At L1, the text that the root `--help` prints MUST be at most 10,000 characters
(Unicode code points, the whole of stdout) when the tool declares contract minor `2.1` or later; a tool that declares
`2.0` SHOULD keep to that limit. A tool with many collections gets there by declaring `groups` (ATIP-0022 3.1), and so
`2.1`: its root `--help` shows the groups and leaves the operations to `<tool> <collection> --help` and `schema`. This
section limits neither the number of collections nor the `--help` of a subcommand.

## 2. Invoking `schema` on the CLI

On the CLI, `schema` (ATIP-0022 1) is invoked as:

```
<tool> schema --json                                  tree (data.kind: "tree")
<tool> schema <OPERATION_OR_COLLECTION> --json        collection or operation (data.kind: "collection" or "operation")
<tool> schema --collection <COLLECTION> --json        collection (data.kind: "collection")
<tool> schema <OPERATION> --schemas --json            JSON Schemas and rejects (data.kind: "schemas")
<tool> schema --errors --json                         error registry (data.kind: "errors")
<tool> schema --error <CODE> --json                   one error entry (data.kind: "error")
<tool> schema --warnings --json                       warning registry (data.kind: "warnings")
<tool> schema --warning <CODE> --json                 one warning entry (data.kind: "warning")
<tool> schema --search "<TASK>" --json                ranked tree (data.kind: "tree", OPTIONAL)
```

`<OPERATION_OR_COLLECTION>` is the positional argument `operation` (`cli.position: 0`): the tool MUST accept an
operation id or collection name (`members.get`, `members`), one spelling each: the dotted id, or the collection name
alone. As with every operation at L1, `schema` also accepts `--input`
(`<tool> schema --input='{"operation":"members.get","schemas":true}' --json`). Without `--json`, `schema` prints
human-readable text, which MAY be the JSON document.

## 3. Invoking `skills list` and `skills get` on the CLI

At L2, the guide operations `skills.list` and `skills.get` (ATIP-0046 1) are invoked as:

- `<tool> skills list [--limit <N>] [--cursor <CURSOR>] [--all] [--fields <PATHS>] [--json]`
- `<tool> skills get <ID> [--full] [--json]` (where `id` has `cli.position: 0`, required, and `--input` is also
  accepted).

At L2, without `--json`, `skills get` prints the guide's Markdown `text` on stdout and exits 0; with `--json`, `skills list`
and `skills get` print a response envelope whose `data` conforms to `{"items": [...]}` and `schema/guide.schema.json`
respectively. At L2, every fenced code line in a guide's Markdown `text` that starts with `<tool> ` MUST parse by ATIP-0033 2 once
`<UPPER_CASE>` placeholders are replaced with valid values (shell pipelines are exempt).
