---
id: ATIP-0006
title: Redaction
status: candidate
requirement: mandatory
binds: [tool]
wire: atip/2
depends: [ATIP-0002@4.1]
conformance: spec/coverage.json
implemented-in: [packages/atip, crates/atip]
x-level: L0
revisions:
  - {rev: "1.0", date: "2026-12-03", class: major, author: atip-COL, reviewer: Spec2Review, summary: "first numbered draft: redaction, moved from the core without a change of rule"}
  - {rev: "2.0", date: "2026-12-05", class: major, author: atip-COL, reviewer: Pr86Review, summary: "a refusal produced by input validation, framing or the binding no longer carries `received` and repeats no input value in `message`, `hint` or `details`; `received` is for a tool's own refusal of a value it knows holds no secret; a followable step may carry the validated arguments it needs, never those of an operation that may hold a secret"}
  - {rev: "2.1", date: "2026-12-23", class: minor, author: atip-COL, reviewer: CloseReview, status: candidate, summary: "candidate: every MUST names its check in `spec/coverage.json`, or the reason why no program can judge it"}
---

# ATIP-0006: Redaction

This specification defines what a tool keeps out of every answer in the `atip/2` contract: secrets, and the text of other people or systems in `hint` and `next`.

The key words MUST, MUST NOT, REQUIRED, SHOULD, SHOULD NOT, RECOMMENDED, MAY and OPTIONAL are to be read as in BCP 14 (RFC 2119, RFC 8174) when, and only when, they appear in all capitals.

## 1. Redaction and untrusted text

1.1. **Redaction.** Tokens, passwords, secret keys and credentials MUST NOT appear in `error`, `meta`, `meta.next`,
`error.hint` or any report that does not exist specifically to display them. When an error's `received` value may hold a
secret, it MUST be replaced with `"<redacted>"`. A refusal produced by input validation, by framing or by a binding MUST NOT
carry `received` and MUST NOT repeat an input value in `message`, `hint` or `details`: it names the argument and the rule
that was broken, not the value. `received` is for a tool's own refusal of a value it knows holds no secret. A step the caller can follow (an `error.hint`
step or `meta.next`, ATIP-0021) MAY carry the validated arguments it needs to be followed; an operation whose arguments may
hold a secret MUST NOT be offered as a followable step with them. A hint that restarts a listing (`CURSOR_INVALID`) is prose
and repeats none.

1.2. **Untrusted text is data.** Text originating from other people or external systems is data: a tool MUST NOT
interpret it as instructions and SHOULD NOT copy it into `error.hint` or `meta.next`. Over MCP and agent loops a model
reads the envelope directly, so keeping untrusted text out of `hint` and `next` is the tool's primary defence against
prompt injection.
