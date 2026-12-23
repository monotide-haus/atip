---
id: ATIP-0024
title: Request processing
status: candidate
requirement: mandatory
binds: [tool]
wire: atip/2
depends: [ATIP-0007@1.2, ATIP-0023@1.1]
conformance: spec/coverage.json
implemented-in: [packages/atip, crates/atip]
x-level: L1
revisions:
  - {rev: "1.0", date: "2026-12-03", class: major, author: atip-COL, reviewer: Spec2Review, summary: "first numbered draft: the order in which a request is judged, moved from the core and Annex S without a change of rule"}
  - {rev: "1.1", date: "2026-12-10", class: minor, author: atip-COL, reviewer: Issue164Review, summary: "1.1 step 1: a credential presented again after it was valid once is refused with AUTHENTICATION_REQUIRED, reason REPLAYED, as an invalid or expired one is (ATIP-0002 4.3; issue #164)"}
  - {rev: "2.0", date: "2026-12-22", class: major, author: atip-COL, reviewer: BriefReview, summary: "on a binding with options, an undeclared option is refused while the request is framed, before the input document is validated"}
  - {rev: "2.1", date: "2026-12-23", class: minor, author: atip-COL, reviewer: CloseReview, status: candidate, summary: "candidate: every MUST names its check in `spec/coverage.json`, or the reason why no program can judge it"}
---

# ATIP-0024: Request processing

This specification defines, in the `atip/2` contract, the order in which a request is judged, so that every implementation reports the same first failure and every early failure is a refusal.

The key words MUST, MUST NOT, REQUIRED, SHOULD, SHOULD NOT, RECOMMENDED, MAY and OPTIONAL are to be read as in BCP 14 (RFC 2119, RFC 8174) when, and only when, they appear in all capitals.

## 1. Processing order

1.1. On every binding, a request is processed in this order, and steps 1–3 read no state:

1. **Decode and frame** the transport request into `{operation, arguments}`, in this order:
   1. on a binding that carries a credential with the request, the credential: one presented and invalid, expired or replayed is
      refused with `AUTHENTICATION_REQUIRED` (reason `INVALID`, `EXPIRED` or `REPLAYED`), and a request that presents none goes on
      with no caller;
   2. the operation (or route and method): a collection without a verb or no operation is `OPERATION_REQUIRED`, an id
      outside the catalog `OPERATION_NOT_FOUND` (a binding MAY answer both with `AUTHENTICATION_REQUIRED`, reason
      `MISSING`, when the request has no caller and the deployment requires one for any operation, so that a caller
      without a credential cannot enumerate the catalog), followed by any method check of the binding;
   3. a caller, when the resolved operation requires one and the request has none (`AUTHENTICATION_REQUIRED`, reason
      `MISSING`);
   4. the binding's body presence, media type, URL parameter, header syntax, and `input.maxBytes` checks
      (`INPUT_INVALID` with a framing reason, or `INPUT_TOO_LARGE` before parsing where declared), the form of argv and
      options the operation does not declare (`UNKNOWN_ARGUMENT`), then assembling the input document from the transport
      places.
2. **Validate against `query.limits`, `Input` and argument rules**: when `where` or `include` is present, check
   `query.limits` (`depth`, `listItems`, `conditions`, ATIP-0031 4) before reporting any `Input` schema
   failure on `where`, refusing a limit violation with `INPUT_TOO_LARGE` (reason `TOO_COMPLEX`) so that an overly deep
   or overly long `where` never answers `INPUT_INVALID`; check unknown argument keys of the input document (`INPUT_INVALID`,
   reason `UNKNOWN_ARGUMENT`, with `expected` listing every declared argument name of the operation), argument types,
   `possibleValues`, `domain` and the dot-segment and R2 rules on `id` and `parent` (`INVALID_VALUE`), `required`
   arguments (`MISSING_ARGUMENT`, with `expected` listing every declared argument name of the operation), and the query
   profile rules of ATIP-0031 and ATIP-0032 (`UNKNOWN_FIELD`, `OPERATOR_NOT_ALLOWED`, `SORT_NOT_ALLOWED`,
   `RELATION_NOT_ALLOWED`, `INVALID_VALUE`), after filling any absent arguments from declared CLI `env` variables or
   defaults where applicable. When one input document has several validation errors, the tool MAY list all of them in
   `error.details` (ATIP-0002 1.1). The checks of this step run in a fixed order, so that every implementation reports the same
   error for a document that breaks several rules: (a) `query.limits` on `where` and `include`; (b) on `id` and then
   on `parent`, the pattern, then the dot-segment rule, then R2; (c) the query profile rules on `where`, then `sort`,
   then `include`, where everything about a relation's options except the upper bound of its `limit` belongs here; (d)
   `maxLimit` on `limit`, then on `include.<relation>.limit` in the order `query.relations` declares the relations; (e)
   the `Input` schema: required arguments, then unknown argument keys, then values. The code and `error.field` of the
   answer are those of the first class that fails. Which of several failures inside one class is reported first is
   fixed only as far as this list says.
3. **Check `constraints` and `validators`** (ATIP-0023 1.1) on the complete argument set, refusing violations with the
   declared error code (or `INPUT_INVALID`, reason `CONSTRAINT` when a constraint declares no code).
4. **Resolve context and objects, check preconditions** (ATIP-0002 3), reserve `idempotencyKey` when given (ATIP-0043 1), and execute
   the operation. A tool that reads its credential from its own state (a CLI login) authenticates here.

The first failure stops processing and returns a failure envelope. Because steps 1–3 precede any state read or mutation,
every failure in steps 1–3 is a refusal (`error.refused: true`) and leaves state unchanged. Which operations require a
caller is a deployment's choice and not part of the catalog.

## 2. No silent coercion or ignored arguments

2.1. **No silent coercion or ignored arguments.** An unknown operation, argument, query field, operator, sort field,
   relation or enum value is refused before any effect, with `expected` and `suggestions` (and for an unknown or missing
   argument, `expected` lists every declared argument name of the operation, ATIP-0002 1.1); nothing is
   auto-corrected. An argument an operation cannot honour with the others is refused by pointer rather than being
   ignored.
