---
id: ATIP-0023
title: Argument constraints
status: candidate
requirement: mandatory
binds: [tool]
wire: atip/2
depends: [ATIP-0022@2.0, ATIP-0020@1.1]
registers: [catalog-rules, reasons, unknown-values]
conformance: spec/coverage.json
implemented-in: [packages/atip, crates/atip]
x-level: L1
revisions:
  - {rev: "1.0", date: "2026-12-03", class: major, author: atip-COL, reviewer: Spec2Review, summary: "first numbered draft: constraints, validators and `rejects`, moved from the core and Annex S without a change of rule"}
  - {rev: "1.1", date: "2026-12-23", class: minor, author: atip-COL, reviewer: CloseReview, status: candidate, summary: "candidate: every MUST names its check in `spec/coverage.json`, or the reason why no program can judge it"}
  - {rev: "1.2", date: "2026-12-25", class: minor, author: atip-COL, reviewer: ReplayTextReview, summary: "1.1: the pairing of `commit` and `planDigest`, which the two arguments imply (ATIP-0041 1.3), need not be declared"}
---

# ATIP-0023: Argument constraints

This specification defines, in the `atip/2` contract, how a tool declares and enforces stateless rules across arguments: constraints, validators and `rejects`.

The key words MUST, MUST NOT, REQUIRED, SHOULD, SHOULD NOT, RECOMMENDED, MAY and OPTIONAL are to be read as in BCP 14 (RFC 2119, RFC 8174) when, and only when, they appear in all capitals.

## 1. Constraints and validators

1.1. **Constraints and validators.** Every stateless relation between two or more arguments MUST be declared in
`constraints`:

| `rule` | Members | Holds when |
|---|---|---|
| `atLeastOne`, `exactlyOne`, `atMostOne` | `names` (array of ≥ 2 argument names) | At least one, exactly one, or at most one of `names` is given in the input document |
| `requires` | `if: {name, in?}`, `require` (array of ≥ 1 argument names) | When `if` holds (the argument `name` is given, or given with a value in `in`), every argument in `require` is given |
| `forbids` | `if: {name, in?}`, `forbid` (array of ≥ 1 argument names) | When `if` holds (as for `requires`), no argument in `forbid` is given |

An argument is **given**, for these rules and for the pairing of `commit` and `planDigest` (ATIP-0041 1.3), when the input
document holds it with a value other than the argument's default: `false` for a `boolean` (ATIP-0019 1.1), the declared
`default` for any other argument. An argument at its default counts as absent, so `{"errors": false}` gives nothing and
a `limit` equal to its default `50` is not given against an `atMostOne` of `limit` and `all`. The value `in` compares is
the value in the document.

The pairing of `commit` and `planDigest` is implied by the two arguments (ATIP-0041 1.3) and need not be declared.

Each constraint MAY carry `code` (a registered refusal code, defaulting to `INPUT_INVALID` with reason `CONSTRAINT`) and
`help`. When a constraint fails, `error.field` is the JSON Pointer to an argument the caller can add or remove to
satisfy the rule.

**Validators** declare any other stateless check on one or more arguments that lies outside the domain profile of `ATIP-0020`
and `constraints`: `{arguments, code, description}`, where `arguments` lists the argument names inspected, `code` is a
registered refusal code (`refused: true`), and `description` states the rule clearly enough for a caller to construct a
valid value. The `schemas` answer for the operation (ATIP-0022 6.1) carries `rejects`: one non-empty array of input documents per
validator, in the same order, where each document passes `Input` and `constraints` and is refused by that validator.

## 2. Constraints and validators in the catalog

5. **Constraints and implied members.** Every argument name and `code` of a constraint resolves (`code` in `errors` or
   implied); no relation is stated twice; an operation document lists neither an implied code nor an implied argument
   (ATIP-0019 5.1, ATIP-0022 5.2).
12. **Validators and `rejects`.** A validator names arguments of the operation; its `code` is in `errors` (or implied)
    with `refused: true` in the error registry; each entry of `rejects` in the `schemas` answer is a non-empty list of
    input documents (one list per validator, in the operation document's order) where every document validates against
    `Input`, satisfies every declared constraint, and is not in `examples`.
