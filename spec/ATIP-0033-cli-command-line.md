---
id: ATIP-0033
title: CLI command line
status: candidate
requirement: mandatory
binds: [tool, caller]
wire: atip/2
depends: [ATIP-0022@2.0, ATIP-0029@1.1, ATIP-0010@1.1, ATIP-0011@1.1, ATIP-0027@2.1]
registers: [cli-flags]
conformance: spec/coverage.json
implemented-in: [packages/atip, crates/atip]
x-level: L1
revisions:
  - {rev: "1.0", date: "2026-12-03", class: major, author: atip-COL, reviewer: Spec2Review, summary: "first numbered draft: how argv names an operation and its arguments, the reserved flags and the rules a CLI catalog keeps, moved from the CLI binding and the core without a change of rule"}
  - {rev: "2.0", date: "2026-12-05", class: major, author: atip-COL, reviewer: Pr86Review, summary: "the refusal of an empty piece of a comma list carries no `received` (ATIP-0006 1.1)"}
  - {rev: "3.0", date: "2026-12-22", class: major, author: atip-COL, reviewer: BriefReview, summary: "which argv is malformed, the reason and `field` of each case, and the order in which faults are reported; rule 5 of 5.1 is dropped, since a request that names no operation is answered so whatever options follow"}
  - {rev: "3.1", date: "2026-12-23", class: minor, author: atip-COL, reviewer: CloseReview, status: candidate, summary: "candidate: every MUST names its check in `spec/coverage.json`, or the reason why no program can judge it"}
---

# ATIP-0033: CLI command line

This specification defines, in the `atip/2` contract, how argv names an operation and its arguments on a command line: command words, the argv grammar, option derivation, the `cli` metadata of an argument, the reserved flags and operands, and the rules a CLI catalog keeps.

The key words MUST, MUST NOT, REQUIRED, SHOULD, SHOULD NOT, RECOMMENDED, MAY and OPTIONAL are to be read as in BCP 14 (RFC 2119, RFC 8174) when, and only when, they appear in all capitals.

## 1. Command path and option derivation

1.1. On the command line, an operation id `{collection}.{verb}` (`members.list`, `members.get`, `plan-items.create`,
`skills.get`) is written as the collection word followed by the verb word (`<tool> members list`, `<tool> members get`,
`<tool> plan-items create`, `<tool> skills get`), using the plural collection name (or singular for a singleton) as
declared in the catalog. A root operation id (`schema`, `lint`, `build`) is written as one word (`<tool> schema`,
`<tool> lint`, `<tool> build`). On an operation that acts on one item of a non-singleton collection (`get`, `update`,
`delete`, or an action with `on: "item"`), the reserved argument `id` is the positional operand (`cli.position: 0`,
`<tool> members get 41`, `<tool> members tag 41 --tag oncall`). A request that stops at a collection word or runs the
bare executable without a verb is refused with `OPERATION_REQUIRED` (exit 2), `expected` listing the operation ids of
that collection (or the top-level operation ids and collection names when bare). An unknown command word is refused
with `OPERATION_NOT_FOUND` (exit 2), `expected` listing the operation ids of that collection when the first word names a
known collection, or the root operation ids and collection names otherwise (ATIP-0018 1.2).

1.2. Every non-positional argument (`cli.position` absent) has a long option flag derived from its camelCase name
(ATIP-0018 1.4) by converting each uppercase ASCII letter `A`–`Z` to `-` followed by its lowercase letter and
prefixing `--`: `forAgent` becomes `--for-agent`, `planDigest` becomes `--plan-digest`, `idempotencyKey` becomes
`--idempotency-key`, `dryRun` becomes `--dry-run`, `parent` becomes `--parent`, `where` becomes `--where`, `sort`
becomes `--sort`, `include` becomes `--include`.

1.3. On the CLI, the long option name is derived from the argument name by converting each capital letter to `-` and lower case
(`forAgent` becomes `--for-agent`), and the pattern of `ATIP-0018` 1.4 makes this derivation reversible (1.2).

## 2. Argv syntax

2.1. Every conforming CLI parser MUST accept at least this grammar, and callers (examples, guides, rendered steps) use
only it. It is RFC 5234 ABNF over argv elements: `SEP` separates argv elements, and a `-word` rule matches one whole
argv element.

```abnf
invocation    = *( global SEP ) path *( SEP argument ) [ SEP "--" *( SEP operand-word ) ]
path          = command-word [ SEP command-word ]
command-word  = name
argument      = option / free-operand
option        = long-switch / long-joined / long-separate / short-form
long-switch   = "--" name                         ; a boolean argument, or one occurrence of a cli.count argument
long-joined   = "--" name "=" value               ; value: the rest of the element, possibly empty
long-separate = "--" name SEP plain-word          ; the next element is the value; it does not start with "-"
short-form    = "-" ALPHA [ SEP plain-word ]      ; only for declared cli.short options
global        = option                            ; options accepted before the path, e.g. --json
free-operand  = plain-word                        ; before "--"
plain-word    = "-" / ( first-char *CHAR )        ; a non-empty element not starting with "-", or exactly "-"
operand-word  = *CHAR                             ; after "--", any element is an operand
value         = *CHAR
name          = lower *( lower / DIGIT ) *( "-" 1*( lower / DIGIT ) )
lower         = %x61-7A
DIGIT         = %x30-39
ALPHA         = %x41-5A / %x61-7A
first-char    = %x01-2C / %x2E-10FFFF             ; any character except "-"
CHAR          = %x01-10FFFF                       ; any Unicode scalar value except NUL
```

2.2. A repeatable option is given once per value on argv, in order, or as a comma-separated list when it declares
`cli.commaList: true` (3.2); a `cli.count` option is given once per occurrence (`--verbose --verbose` produces `2`).
`--name=value` equals `--name value`; a value that is empty or starts with `-` (other than `-` alone, such as
`--sort=-joinedAt,id`) is written in the joined form `--name=value`, and a tool MUST accept the joined form for every
valued option. The first `--` element ends options, and a tool MUST accept positional operands after `--`. A short
option (`-f`) equals its long option and is never joined (`-f=val`) or bundled (`-abc`).

2.3. On argv and in `cli.env` environment variables, an `integer` argument word matches `-?(0|[1-9][0-9]*)` within
±(2^53−1), a `number` argument word is parsed in JSON number syntax to the nearest finite binary64 value
(ATIP-0019 2), a `boolean` switch flag sets `true`, and a `json` argument word (such as `--where` or
`--include`) is parsed as UTF-8 JSON (refusing top-level `null`, and for `--where` refusing `null` anywhere inside,
ATIP-0031 3). Inside an `--input` JSON document, `integer` and `number` values MUST be JSON numbers, never
strings (ATIP-0019 1.1).

2.4. **Malformed argv.** A tool MUST refuse each case of this table with exit 2 and `INPUT_INVALID`, or the finer code it registers in its place (ATIP-0002 4.2). An `INPUT_INVALID` refusal MUST carry the reason and the `field` of its case. "Before `--`" means after the command words and before the first `--` that is an element of its own.

| Case | `reason` | `field` |
|---|---|---|
| **Value missing.** An option that takes a value ends argv, or the next element starts with `-` and is not `-` alone | `SYNTAX` | `""` |
| **Value on a switch.** A value is joined to a `boolean` or `cli.count` option, or to `--json`, `--help` or `--version`; an empty value counts | `SYNTAX` | `""` |
| **Option repeated.** An option that takes one value is given again, with the same value or another | `SYNTAX` | `""` |
| **Not an option.** An element before `--` starts with `-` and is none of `-`, `--name`, `--name=value` and `-` with one letter, `name` as in 2.1 | `SYNTAX` | `""` |
| **Option undeclared.** A long or short option that is neither an option of the operation nor a transport flag of section 4; the name of an operand is no option | `UNKNOWN_ARGUMENT` | `"/<name>"`: the camelCase name, or the letter of a short option |
| **Operand beyond the positions.** An operand, before or after `--`, for which no `cli.position` is left | `SYNTAX` | `""` |

These cases hold for `--input` as for any option that takes one value. A `boolean` option or `--json` given again means what it means once. An empty element is a word: a value or an operand.

2.5. **Order.** The command words are resolved first (1.1), after any tool-wide option the tool accepts before them; an unknown word is `OPERATION_NOT_FOUND`, whatever else argv holds. With `--json`, `--help` and `--version` are answered next (ATIP-0035 1.2). A request that names no operation is then `OPERATION_REQUIRED`, whatever else argv holds. The elements before `--` are then read in order, and the first one at fault is the answer. Operands are counted last. Only an argv without a fault is read further: the source of `--input`, then the values (2.3).

## 3. Argument `cli` metadata and comma lists

3.1. In the CLI `schema` catalog (ATIP-0019 5.1), an argument object MAY carry `cli`:

| Member | Type | Default | Meaning |
|---|---|---|---|
| `position` | integer ≥ 0 | absent | Zero-based positional operand index (`0`, `1`, …). When absent, the argument is a flag option. On an operation on one item, `id` has `position: 0`. |
| `variadic` | boolean | `false` | Only on the highest-numbered `position` (which MUST also have `repeatable: true`): the operand accepts one or more positional words as an array. |
| `short` | string (`^[a-zA-Z]$`) | absent | One-letter short flag (`-s`). Prohibited when `position` is present. |
| `valueName` | string | Upper-case snake name (`FOR_AGENT`) | Placeholder shown in `--help` (`^[A-Z0-9_\|:=@.-]*[A-Z][A-Z0-9_\|:=@.-]*$`). Omitted for `boolean` and `cli.count`. |
| `env` | string (`^[A-Z][A-Z0-9_]*$`) | absent | Environment variable read when the argument is given neither on argv nor in `--input`. Prohibited when `position` is present. |
| `commaList` | boolean | `false` | One argv or `env` value is split on `,` into array elements (3.2). Prohibited when `position` is present. |
| `count` | boolean | `false` | Only on `valueType: "integer"` with `position` absent: each `--name` flag occurrence increments the integer from `0`. |

3.2. **Comma lists (`cli.commaList`).** A repeatable option (`repeatable: true`, `position` absent) whose `valueType`
is `string`, `integer`, `number`, `path` or `enum` MAY declare `cli.commaList: true` (the reserved argument `sort` is a
comma list, ATIP-0031 5). A comma `,` is then never part of one of its values on any channel (5.2 rule 6;
for `--fields` and `--sort`, a comma inside a bracketed field path key does not separate entries,
ATIP-0029 1). Each of its argv values (`--tag=a,b`, `--tag a,b`, `-t a,b`) and its `cli.env` value is
split on `,` into elements in order; each piece is validated as one value of the argument (`valueType`,
`possibleValues`, `domain`), pieces are not trimmed, and multiple flag occurrences concatenate in order
(`--tag a,b --tag c` yields `["a", "b", "c"]`). An empty piece (`a,,b`, `a,`, or `""`) is refused with `INPUT_INVALID`
(reason `INVALID_VALUE`), no `received`. `default` and an `--input` value are typed JSON arrays and are not
split on commas: an array element in `--input` that contains `,` fails the argument's `domain`.

3.3. **Context precedence (`meta.context`).** For any argument that declares `cli.env`, an explicit value on argv or
in `--input` takes precedence over the environment variable, which takes precedence over discovery or `default`
(ATIP-0001 1.6).

## 4. Reserved CLI flags and operands

Every tool uses these reserved names when it offers the corresponding capability:

| CLI operand or flag | Core argument or transport role | Allowed in `--input` |
|---|---|---|
| `<ID>` (`cli.position: 0`), or `--id <ID>` on `create` / `on: "collection"` | Reserved argument `id` (ATIP-0018 1.4, ATIP-0019 4.1) | Yes (`"id": "…"`) |
| `--parent <ID>` | Reserved argument `parent` (ATIP-0018 1.2, ATIP-0019 4.1) | Yes (`"parent": "…"`) |
| `--where <JSON>` | Reserved argument `where` (ATIP-0031 1.1, 2–4) | Yes (`"where": {…}`) |
| `--sort <PATHS>` | Reserved argument `sort` (ATIP-0031 1.1, 5), comma-separated outside bracketed keys | Yes (`"sort": ["…"]`) |
| `--include <JSON>` | Reserved argument `include` (ATIP-0032 1.1, 2) | Yes (`"include": {…}`) |
| `--json` | Transport output selection (ATIP-0010 1) | Never (not an argument) |
| `--input <JSON\|FILE\|->` | Transport input document framing (ATIP-0034 1) | Never (not an argument) |
| `--help`, `-h` | Human help text (ATIP-0035 1) | Never (not an argument) |
| `--version`, `-V` | Human version text (ATIP-0035 1) | Never (not an argument) |
| `--commit` | Control argument `commit: true` (ATIP-0041 1) | Never (control argument) |
| `--plan-digest <DIGEST>` | Control argument `planDigest` (ATIP-0041 1) | Never (control argument) |
| `--limit <N>` | Control argument `limit` (ATIP-0028 1) | Never (control argument) |
| `--cursor <CURSOR>` | Control argument `cursor` (ATIP-0028 1) | Never (control argument) |
| `--all` | Control argument `all: true` (ATIP-0028 1) | Never (control argument) |
| `--fields <PATHS>` | Control argument `fields` (ATIP-0030 1.1), split on `,` outside bracketed keys (ATIP-0029 1) | Never (control argument) |
| `--dry-run` | Reserved argument `dryRun: true` (ATIP-0042 1) | Yes (`"dryRun": true`) |
| `--idempotency-key <KEY>` | Reserved argument `idempotencyKey` (ATIP-0043 1) | Yes (`"idempotencyKey": "…"`) |
| `--wait` | Reserved argument `wait: true` (ATIP-0044 1.2) | Yes (`"wait": true`) |
| `--timeout <DURATION>` | Reserved argument `timeout` (ATIP-0044 1.2) | Yes (`"timeout": "…"`) |

`--fields` and `--sort` are accepted with the same comma-separated path syntax in both JSON mode and text mode.

## 5. CLI design and catalog rules

Normative at L1, complementing ATIP-0027 and ATIP-0022 7.

### 5.1. Command-line design rules

1. **Operands (`id`).** The operand `id` of an operation on one item is stated in 1.1. Other operations MAY
   declare a positional operand for the one kind of target object they act on or show (`0`, and `1` when two objects
   have a natural order; `cli.variadic: true` on the last position for one or more objects). Context (repository,
   project, workspace, environment) and `parent` (`--parent <ID>`) are never positional operands; values that modify the
   operation are flag options.
2. **Collection words, option names and short flags.** Command words are `<collection> <verb>` (with the plural
   collection name as declared in the catalog, or singular for a singleton) or `<verb>` for a root operation; a tool
   MUST NOT use a singular CLI alias for a plural collection. CLI options are lower kebab-case long flags derived from
   the camelCase argument name (1.2). A tool SHOULD NOT define single-letter `cli.short` flags other than `-h` and
   `-V`, and MUST declare in `cli.short` every short flag it accepts. Prefix abbreviation of options or command words
   (`--for-a` for `--for-agent`) MUST NOT be accepted.
3. **Value names across collections.** When two collections use the same argument name with different collection-scoped
   meanings (ATIP-0027 1.3), their `cli.valueName` placeholders MUST differ (`--group USER_GROUP` vs.
   `--group REPO_GROUP`).
4. **Relative paths.** File-system paths (`valueType: "path"`, `--input <FILE>`, and paths recorded in `meta.context`)
   are resolved and reported relative to the process's current working directory, both on argv and inside `--input`.

### 5.2. CLI catalog self-description rules

In addition to ATIP-0022 7, every `schema` catalog with `binding: "cli"` satisfies:

1. **Positions.** Within an operation's full argument set, `cli.position` values (when present) form a contiguous
   sequence `0, 1, …, k − 1`. On an operation on one item (`get`, `update`, `delete`, or an action with `on: "item"` on
   a non-singleton collection), `id` has `cli.position: 0`. Only the argument at position `k − 1` may have
   `cli.variadic: true`, and an argument with `cli.position` has `repeatable: true` if and only if `cli.variadic` is
   `true` (so `Input` derives an array property from `repeatable` alone on every binding). An argument with
   `cli.position` never has `cli.short`, `cli.env`, `cli.commaList` or `cli.count`, and its `valueType` is never
   `boolean`.
2. **Short letters and `cli.env`.** `cli.short` letters are unique within an operation's full argument set (and never
   `h` or `V`).
3. **Counts and booleans.** `cli.count: true` appears only on an argument with `valueType: "integer"`, `required:
   false`, `repeatable: false`, and `cli.position` absent. Neither a `boolean` argument nor an argument with
   `cli.count: true` declares `cli.valueName` or `possibleValues`.
4. **Default values in `cli`.** Default-valued members of `cli` (`variadic: false`, `commaList: false`, `count: false`,
   and `valueName` when equal to the argument name converted to `UPPER_SNAKE_CASE`) are omitted (ATIP-0022 5.2).
6. **Comma lists.** An argument with `cli.commaList: true` has `repeatable: true`, `cli.position` absent, `valueType`
   in `["string", "integer", "number", "path", "enum"]`, and (apart from bracketed field path keys in `sort`,
   ATIP-0031 5) cannot admit `,` in any single value: no member of `possibleValues` and no element of
   `default` contains `,`, and for `string` or `path` the argument has a `domain.pattern` none of whose literals or
   character classes admits `,` (such as `^[a-z][a-z0-9-]*$` or `^[^,\n\r]+$`).
