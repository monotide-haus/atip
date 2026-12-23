---
id: ATIP-0009
title: Conformance
status: candidate
requirement: mandatory
binds: [tool, caller]
wire: atip/2
depends: [ATIP-0004@3.2, ATIP-0005@1.2, ATIP-0022@1.2]
conformance: spec/coverage.json
implemented-in: [packages/atip, crates/atip]
x-level: L0
revisions:
  - {rev: "1.0", date: "2026-12-03", class: major, author: atip-COL, reviewer: Spec2Review, summary: "first numbered draft: the conformance claim and the declared exception, moved from the core without a change of rule; the table of levels stays in the core"}
  - {rev: "1.1", date: "2026-12-05", class: minor, author: atip-COL, reviewer: Pr86Review, decision: decisions/D63-level-is-per-sentence.md, summary: "the table of levels is spec/LEVELS.md, generated from the x-level headers and the sentences that say \"At Lx\"; the prose columns of the core's former table (what each level adds on each binding) are dropped, since the generated table lists the specifications and sentences of each level; the sentence that levels are cumulative moved here from the core, and 1.2 and 2.1 to 2.3 name the generated table"}
  - {rev: "2.0", date: "2026-12-05", class: major, author: atip-COL, reviewer: Spec2Review, decision: decisions/D63-level-is-per-sentence.md, summary: "the rule that an exception is declared through the output kind and `effectNote` says \"At L1\": the declaration lives in the operation document, which exists from L1"}
  - {rev: "2.1", date: "2026-12-23", class: minor, author: atip-COL, reviewer: CloseReview, status: candidate, summary: "candidate: every MUST names its check in `spec/coverage.json`, or the reason why no program can judge it"}
---

# ATIP-0009: Conformance

This specification defines when a tool and a caller conform to the `atip/2` contract, what a conformance claim names on each binding, and the one way to declare an exception.

The key words MUST, MUST NOT, REQUIRED, SHOULD, SHOULD NOT, RECOMMENDED, MAY and OPTIONAL are to be read as in BCP 14 (RFC 2119, RFC 8174) when, and only when, they appear in all capitals.

## 1. Conformance

1.1. A tool conforms on a binding when every operation, document, status and stream on that binding follows the specifications of `atip/2`, that binding's document, and the annexes for the minor it declares (ATIP-0004 2.4) and the level it claims. A caller
conforms when it reads documents as ATIP-0005 1.1 and ATIP-0004 2.5 say and acts only on what the protocol defines, never on
`error.message` or human-facing text.

1.2. **Claims and levels.** Levels are cumulative and mean the same capability set on every binding; `spec/LEVELS.md` lists, for each level and
binding, the specifications whose body is of that level and the sentences of that level that stand in a specification of another. A
conformance claim names the minor, the binding and the level: `"ATIP 2.0 CLI L2"`, `"ATIP 2.0 HTTP L1"`, `"ATIP 2.0 MCP L1"`. A tool makes
one claim per binding it serves, and at L1 or L2 its `schema` tree declares `binding`, `level` and `surface` (ATIP-0022 3.1). A tool MUST NOT
claim a level whose rules it does not follow.

1.3. A rule never requires a feature of a higher level; a mention of one applies only to a tool that offers it. A tool
MAY offer higher-level features; what it offers MUST follow the specifications of `atip/2` and its binding.

1.4. **Exceptions.** At L1, an exception (such as a CLI passthrough command or a hook whose stdin another program owns) MUST be declared
through the output kind (ATIP-0022 5.3) and `effectNote` (ATIP-0022 5.1); there is no other exception mechanism.

## 2. Claims on a binding

2.1. **Levels on the CLI.** A CLI tool claims `"ATIP 2.0 CLI L0"`, `"ATIP 2.0 CLI L1"` or `"ATIP 2.0 CLI L2"` as
defined in `spec/LEVELS.md`.

2.2. **Levels on HTTP.** An HTTP tool claims `"ATIP 2.0 HTTP L0"`, `"ATIP 2.0 HTTP L1"` or `"ATIP 2.0 HTTP L2"` as
defined in `spec/LEVELS.md`.

2.3. **Levels on MCP.** An MCP server claims `"ATIP 2.0 MCP L0"`, `"ATIP 2.0 MCP L1"` or `"ATIP 2.0 MCP L2"` as defined
in `spec/LEVELS.md`.
