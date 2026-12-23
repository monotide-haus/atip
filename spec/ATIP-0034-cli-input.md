---
id: ATIP-0034
title: CLI input document
status: candidate
requirement: mandatory
binds: [tool, caller]
wire: atip/2
depends: [ATIP-0033@3.1, ATIP-0024@2.1, ATIP-0021@1.2]
registers: [cli-flags, core-codes, reasons]
conformance: spec/coverage.json
implemented-in: [packages/atip, crates/atip]
x-level: L1
revisions:
  - {rev: "1.0", date: "2026-12-03", class: major, author: atip-COL, reviewer: Spec2Review, summary: "first numbered draft: how one JSON document gives an operation's arguments on the command line, how it merges with argv, and how a caller renders a step into argv, moved from the CLI binding without a change of rule"}
  - {rev: "2.0", date: "2026-12-22", class: major, author: atip-COL, reviewer: BriefReview, summary: "malformed argv is refused before `--input` is read"}
  - {rev: "3.0", date: "2026-12-23", class: major, author: atip-COL, reviewer: BriefReview, summary: "2.2 states the refusal of a batch by an operation without batch input, and of a value that is neither an object nor an array, moved from `ATIP-0047` 1"}
  - {rev: "3.1", date: "2026-12-23", class: minor, author: atip-COL, reviewer: CloseReview, status: candidate, summary: "candidate: every MUST names its check in `spec/coverage.json`, or the reason why no program can judge it"}
---

# ATIP-0034: CLI input document

This specification defines, in the `atip/2` contract, how one JSON document gives the arguments of an operation on the command line (`--input`), how it merges with argv, and how a caller renders a step `{operation, arguments}` into argv.

The key words MUST, MUST NOT, REQUIRED, SHOULD, SHOULD NOT, RECOMMENDED, MAY and OPTIONAL are to be read as in BCP 14 (RFC 2119, RFC 8174) when, and only when, they appear in all capitals.

Shape: `schema/cli-input.schema.json`.

## 1. `--input` availability and sources

1.1. At L1, **every operation** MUST accept `--input <JSON|FILE|->`, so that a caller can execute any step
`{operation, arguments}` without consulting the catalog to know which arguments are positional operands or flags (section 4).

1.2. A value starting with `{` or `[` is parsed as inline UTF-8 JSON; `-` reads UTF-8 from stdin until EOF; any other
value is read as a file-system path relative to the current working directory (prefix a file literally named `{x}` as
`./{x}`). An empty argument value, an empty file or stdin, or an unreadable file is refused with `INPUT_INVALID` (reason
`EMPTY` or `UNREADABLE`), `field` `""`. `--input` given more than once or without a value is malformed argv
(ATIP-0033 2.4).

1.3. Passing `--input -` when stdin is attached to a terminal (TTY) is refused immediately with `INPUT_INVALID`,
reason `STDIN_TTY`, `field` `""`.

1.4. `input.maxBytes` (when declared on the operation) is enforced on the raw byte length of the `--input` source
before JSON parsing (`INPUT_TOO_LARGE`, reason `TOO_MANY_BYTES`, `field` `""`).

## 2. `--input` document shape

2.1. A single invocation's `--input` payload is one JSON object (`schema/cli-input.schema.json`) whose keys are the
operation's camelCase argument names (ATIP-0019 1.1). Positional operands (`id`) are included, by their `name`, never
in an `operands` array. Values follow ATIP-0019 1.1: numbers are JSON numbers (never numeric strings), booleans
are `true` or `false`, repeatable arguments are arrays, and `null` is refused except inside a `json` argument value
(and inside `where`, `null` is refused too, ATIP-0031 3).

2.2. **Batches.** A payload that is a JSON array, or more than one white-space-separated JSON value (NDJSON), is a
batch. An operation that does not declare `input.batch: true` refuses it with `INPUT_INVALID`, reason
`BATCH_UNSUPPORTED`, `field` `""`. One JSON value that is neither an object nor an array is refused with `NOT_OBJECT`,
`field` `""`. What an operation that declares it does is in ATIP-0047.

## 3. Control arguments and merging `--input` with argv

3.1. The six control arguments (`commit`, `planDigest`, `limit`, `cursor`, `all`, `fields`, ATIP-0019 4.2)
and the transport flags (`json`, `input`, `help`, `version`) MUST NOT appear as keys inside an `--input` object or batch
item. If any control argument key appears in `--input`, the tool refuses with `INPUT_INVALID`, reason
`CONTROL_IN_DOCUMENT`, `field` `"/<key>"` (`"/commit"`, `"/limit"`).

3.2. **Processing and merge with argv.** Steps 1–6 read no workspace state; the first failure answers with exit 2 and
nothing changed:

1. **Refuse malformed argv** (ATIP-0033 2.4). Then **read and frame** `--input` (sections 1 and 2, and ATIP-0047 1.2 for a batch the operation takes): enforce `input.maxBytes` (`INPUT_TOO_LARGE`) and parse JSON (`INPUT_INVALID`
   with `EMPTY`, `UNREADABLE`, `STDIN_TTY`, `NOT_JSON`, `NOT_OBJECT`, `BATCH_UNSUPPORTED`, or `CONTROL_IN_DOCUMENT`).
2. **Parse argv** options and positional operands according to ATIP-0033 2 (without checking `required` or `constraints` yet, so
   that `--input` may supply required arguments such as `id`).
3. **Compare and merge** explicit arguments given on argv with those in the `--input` document: if an argument is given
   explicitly on both argv and `--input` with different normalised values (arrays compared in element order, objects by
   members), refuse with `INPUT_CONFLICT`, `field` `"/<name>"` (`"/id"`, `"/round"`). If both give the exact same
   value, merge them.
4. **Fill absent arguments** from declared `cli.env` environment variables, then from declared `default` values. Values
   from `cli.env` or `default` are not considered explicitly given for `constraints` (ATIP-0023 1.1).
5. **Validate the merged input document** against the operation's derived `Input` schema (`UNKNOWN_ARGUMENT`,
   `MISSING_ARGUMENT`, `INVALID_VALUE`), the dot-segment and R2 rules on `id` and `parent` (`INVALID_VALUE`), the query
   profile rules (ATIP-0031, ATIP-0032), `constraints` (`CONSTRAINT` or the constraint's `code`), and `validators`
   (the validator's `code`). Every argument error sets `error.field` to the argument's RFC 6901 JSON Pointer (`"/id"`,
   `"/tags/0"`, `"/where/role/$in"`), regardless of whether the value came from argv, `cli.env` or `--input`.
6. **Execute** the operation (ATIP-0024 1.1 step 4).

When `--input` is not used, steps 2, 4, 5 and 6 run identically on the input document assembled from argv, reporting the
same error codes and JSON Pointers in `error.field`.

## 4. Rendering a step `{operation, arguments}` to CLI argv (Table T9)

A caller renders a core step `{operation, arguments}` into a CLI invocation by applying this rule:

1. Start with the executable `<tool>`, followed by the words of `operation` split on `.` (`<collection> <verb>`, or
   `<verb>` for a root operation).
2. If the operation is on an item (`get`, `update`, `delete`, or an action with `on: "item"` on a non-singleton
   collection) and `id` is present in `arguments`, the caller MAY either pass `<id>` as the positional operand
   immediately after `<verb>` (and `--parent=<parent>` when `parent` is present) or leave `id` and `parent` in `rest`
   for `--input` in step 4.
3. For each of the six control arguments present in `arguments`, append its CLI flag in order:
   - `commit: true` → `--commit`
   - `planDigest: "<v>"` → `--plan-digest=<v>`
   - `limit: <n>` → `--limit=<n>`
   - `cursor: "<v>"` → `--cursor=<v>`
   - `all: true` → `--all`
   - `fields: ["<a>", "<b>"]` → `--fields=<a>,<b>`
4. Let `rest` be `arguments` with those six control keys (and `id` / `parent` if already emitted in step 2) removed. If
   `rest` has at least one key, append `--input=<compact JSON of rest>`. The order of the members inside that word
   carries no meaning: a tool and a checker read it as parsed JSON.
5. Append `--json`.

For example, the commit step `{"operation": "members.delete", "arguments": {"id": "41", "commit": true, "planDigest":
"sha256:9f2c…"}}` renders as `<tool> members delete 41 --commit --plan-digest=sha256:9f2c… --json` (or with `id` in
`--input='{"id":"41"}'`), and `{"operation": "members.purge", "arguments": {"before": "2020-01-01", "commit": true,
"planDigest": "sha256:9f2c…"}}` renders to:

```
<tool> members purge --commit --plan-digest=sha256:9f2c… --input='{"before":"2020-01-01"}' --json
```

Because every operation accepts `--input` (1.1), `--input` rendering works without consulting the catalog, and a
caller or human user may equally pass `id` as the positional operand and other arguments as flags
(`<tool> members tag 41 --tag oncall --json`); the tool MUST produce the same response for both forms.
