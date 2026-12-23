---
id: ATIP-0010
title: CLI JSON mode
status: candidate
requirement: mandatory
binds: [tool, caller]
wire: atip/2
depends: [ATIP-0002@4.1]
registers: [cli-flags]
conformance: spec/coverage.json
implemented-in: [packages/atip, crates/atip]
x-level: L0
revisions:
  - {rev: "1.0", date: "2026-12-03", class: major, author: atip-COL, reviewer: Spec2Review, summary: "first numbered draft: when a command line is in JSON mode and what the process writes to stdout and stderr, moved from the CLI binding without a change of rule"}
  - {rev: "1.1", date: "2026-12-23", class: minor, author: atip-COL, reviewer: CloseReview, status: candidate, summary: "candidate: every MUST names its check in `spec/coverage.json`, or the reason why no program can judge it"}
---

# ATIP-0010: CLI JSON mode

This specification defines, in the `atip/2` contract, when a command line is in JSON mode and what the process then writes to stdout and stderr, without prompting.

The key words MUST, MUST NOT, REQUIRED, SHOULD, SHOULD NOT, RECOMMENDED, MAY and OPTIONAL are to be read as in BCP 14 (RFC 2119, RFC 8174) when, and only when, they appear in all capitals.

## 1. Output selection (`--json`) and text mode

1.1. Without `--json`, a command runs in **text mode** and prints human-readable output, which is outside the
protocol.

1.2. Every operation whose outputs (ATIP-0022 5.3) include a `report`, an `artifact` or a `stream` MUST
accept `--json`. With `--json`, a `report` or `artifact` operation prints one compact response envelope (2.1), and a
`stream` operation prints NDJSON stream lines (ATIP-0048 1).

1.3. The output kind and the JSON shape MUST NOT depend on whether stdout or stdin is a terminal, on environment
variables (such as `CI` or `TERM`), or on user configuration. Response content MAY reflect declared inputs (`cli.env`
values, context, state), and text-mode styling MAY follow `NO_COLOR` and `TERM`.

1.4. An invocation is in **JSON mode** whenever the argv element `--json` appears anywhere before the first `--`
element, even when argv parsing subsequently fails, so that every parse or framing failure with `--json` prints a JSON
failure envelope on stdout. `--json` MUST be accepted anywhere after the command words and before `--`, and MAY be
accepted before the command words.

## 2. Output channels and interactive limits

2.1. **stdout in JSON mode.** In JSON mode, stdout MUST contain exactly one compact UTF-8 JSON envelope followed by a
single LF (`\n`), both on success and on failure (or, for a `stream` output that starts, one compact UTF-8 JSON line
per stream item, ATIP-0048 1.1).

2.2. **stderr in JSON mode.** In JSON mode, stderr MUST NOT carry the result or the error and SHOULD be empty except for
human progress diagnostics; callers MUST NOT parse stderr.

2.3. **Text mode channels.** In text mode, errors and progress diagnostics go to stderr; a refusal (`error.refused:
true`, exit 2) prints nothing on stdout, while an operation that ran and failed (`error.refused: false`, exit 1) MAY
print its human-readable findings on stdout. In text mode, a tool MAY print `meta.next` steps as human command lines
using the rendering rule of ATIP-0034 4; that text is outside the protocol.

2.4. **No interactive prompts.** A tool MUST NOT prompt for missing input, confirmation or credentials on a terminal or
stdin; a missing required value or missing `--commit --plan-digest` is refused immediately. Only `--input -` and an
argument whose documentation explicitly accepts `-` read stdin, at most once per invocation.

2.5. **Failures before tool code.** Any failure that reaches the tool's own code in JSON mode MUST emit a failure
envelope on stdout. A catastrophic failure before the tool's code runs (such as a dynamic linker or runtime failure)
exits non-zero with stdout empty.
