# ATIP 2: CLI Binding (`atip/2`)

Status: divided into the numbered specifications (`spec/INDEX.md`), each of which states its own status. Binding for the command-line transport of `spec/core.md`.

Contents: 1 Scope and mapping summary · 2 Command words, argv grammar and argument `cli` metadata · 3 Output selection,
reserved flags and text mode · 4 Output channels and interactive limits · 5 Help, version, `schema`, `skills list` and
`skills get` · 6 Outcome and exit status · 7 `--input`, step rendering and batches · 8 Streams · 9 CLI design and
catalog rules · 10 Conformance and checker verification.

---

## 1. Scope and mapping summary

1.1. **Purpose.** This document specifies how an `atip/2` tool exposes operations as a command-line executable (`cli`
binding): how argv words and `--input` map to `{operation, arguments}`, how the response envelope or stream is printed
on stdout, how `ok` and `error.refused` map to process exit statuses, and how a caller renders a step `{operation,
arguments}` into argv.

1.2. **Summary of CLI mappings.**

| Aspect | Core (`spec/core.md`) | CLI binding | Section |
|---|---|---|---|
| Operation `members.get` (or root `schema`) | Operation id `[collection "."] verb` | Command words `<tool> members get` (or `<tool> schema`) | ATIP-0033 1 |
| Collection without verb or bare tool | Refused, `OPERATION_REQUIRED` | Exit 2, `OPERATION_REQUIRED` | ATIP-0033 1, ATIP-0011 1.1 |
| Unknown collection or verb word | Refused, `OPERATION_NOT_FOUND` | Exit 2, `OPERATION_NOT_FOUND` | ATIP-0033 1, ATIP-0011 1.1 |
| Target item `id`; `parent` | Reserved arguments `id` (`on: "item"`), `parent` | `id` is positional operand (`cli.position: 0`), or in `--input`; `parent` is `--parent <ID>`, or in `--input` | ATIP-0033 1, 4 |
| Query and non-control arguments | `where`, `sort`, `include`, and operation arguments | Flags (`--where <JSON>`, `--sort=-joinedAt,id`, `--include <JSON>`, `--for-agent`), positional operands (`cli.position`), or keys in `--input <JSON\|FILE\|->` | ATIP-0033 1 to 4, ATIP-0034 |
| Control arguments | `commit`, `planDigest`, `limit`, `cursor`, `all`, `fields` | Flags only (`--commit`, `--plan-digest`, `--limit`, `--cursor`, `--all`, `--fields a,b`); never in `--input` | ATIP-0033 4, ATIP-0034 3 |
| Output selection | Always envelope or stream | `--json`; without `--json`, text mode for a person (outside the protocol) | ATIP-0010 1 |
| Envelope | `{ok, data\|error, meta}` | With `--json`, one compact UTF-8 JSON line on stdout | ATIP-0010 2.1 |
| Outcome | `ok: true`; `error.refused: false`; `error.refused: true` | Exit 0; exit 1; exit 2 | ATIP-0011 1.1 |
| Stream | `start`, `event`, `end` items | With `--json`, NDJSON on stdout (one compact JSON line per item); exit from `end.result` | ATIP-0048 1 |
| Step `{operation, arguments}` | Transport-free step in `meta.next` | `<tool> [<collection>] <verb> [<ID>] [control flags…] [--input=<JSON>] --json` | ATIP-0034 4 |
| Discovery and guides | `schema`, `skills.list`, `skills.get` | `<tool> schema … --json`, `<tool> skills list [--json]`, `<tool> skills get <ID> [--full] [--json]`, plus first line of root `--help` | ATIP-0035 |

## 2. Command words, argv grammar and argument `cli` metadata

### 2.1. Command path and option derivation

Moved to `ATIP-0033` 1.

### 2.2. Argv syntax

Moved to `ATIP-0033` 2.

### 2.3. Argument `cli` metadata and comma lists

Moved to `ATIP-0033` 3.

## 3. Output selection, reserved flags and text mode

### 3.1. Output selection (`--json`) and text mode

Moved to `ATIP-0010` 1.

### 3.2. Artifacts (`kind: "artifact"`)

Moved to `ATIP-0036` 1.

### 3.3. Reserved CLI flags and operands

Moved to `ATIP-0033` 4.

## 4. Output channels and interactive limits

Moved to `ATIP-0010` 2.

## 5. Help, version, `schema`, `skills list` and `skills get`

### 5.1. `--help` and `--version`

Moved to `ATIP-0035` 1.

### 5.2. Invoking `schema` on the CLI

Moved to `ATIP-0035` 2.

### 5.3. Invoking `skills list` and `skills get` on the CLI

Moved to `ATIP-0035` 3.

## 6. Outcome and exit status

6.1. Moved to `ATIP-0011` 1.1.

6.2. Moved to `ATIP-0011` 2.1.

6.3. Moved to `ATIP-0011` 1.2.

6.4. Moved to `ATIP-0011` 2.2.

## 7. `--input`, step rendering and batches

### 7.1. `--input` availability and sources

Moved to `ATIP-0034` 1.

### 7.2. `--input` document shape

7.2.1. Moved to `ATIP-0034` 2.1.

7.2.2. Moved to `ATIP-0034` 2.2 and `ATIP-0047` 1.1.

### 7.3. Control arguments and merging `--input` with argv

Moved to `ATIP-0034` 3.

### 7.4. Rendering a step `{operation, arguments}` to CLI argv

Moved to `ATIP-0034` 4.

### 7.5. Batches

7.5.1. Moved to `ATIP-0047` 2.1.

7.5.2. Moved to `ATIP-0047` 2.2.

7.5.3. Moved to `ATIP-0047` 2.3.

## 8. Streams

8.1. Moved to `ATIP-0048` 1.1.

8.2. Moved to `ATIP-0048` 1.2.

## 9. CLI design and catalog rules

Moved to `ATIP-0033` 5, but for rule 5 of 9.2, whose half on batches is in `ATIP-0047` 3 and whose half on artifacts is in `ATIP-0036` 2.

### 9.1. Command-line design rules

Moved to `ATIP-0033` 5.1.

### 9.2. CLI catalog self-description rules

Moved to `ATIP-0033` 5.2, but for rule 5, whose half on batches moved to `ATIP-0047` 3 and whose half on artifacts moved to `ATIP-0036` 2.

## 10. Conformance and checker verification

10.1. Moved to `ATIP-0009` 2.1.

10.2. **What the checker verifies on the CLI** (informative; see `approaches/checker.md`). When invoked with
`atip check --bin <BINARY> --binding cli`, the checker exercises the core checks (`spec/core.md` 3.6) by rendering
steps through ATIP-0034 4 and additionally verifies:

- the argv grammar of ATIP-0033 2 (joined and separate long options, `--` operand terminator, short options, repeatable options
  and `cli.commaList`), the refusal of malformed argv (ATIP-0033 2.4) and the order in which its faults are reported
  (ATIP-0033 2.5);
- JSON mode detection before `--` despite argv parse errors (ATIP-0010 1.4), and independence from terminal or environment
  variables (ATIP-0010 1.3);
- exactly one compact JSON document and a trailing newline on stdout (ATIP-0010 2.1), no result or error on stderr (ATIP-0010 2.2), exit
  statuses 0, 1 and 2 matching `ok` and `error.refused` (ATIP-0011 1.1), and no interactive prompt when stdin/stdout is a terminal
  (ATIP-0010 2.4);
- root `--help` first-line pointers to `<tool> schema --json` (L1) and `<tool> skills list` / `<tool> skills get` (L2),
  refusal of `--help --json` and `--version --json` with `INPUT_INVALID` after path resolution (ATIP-0035 1.2), and empty stdout
  on text-mode refusals (ATIP-0010 2.3);
- equivalence of the flag/operand form and the `--input` form on every operation, `INPUT_CONFLICT` when argv and
  `--input` disagree, refusal of control arguments inside `--input` (`CONTROL_IN_DOCUMENT`), and batch preflight and
  execution (`BATCH_INCOMPLETE`) where declared (ATIP-0047 2).
