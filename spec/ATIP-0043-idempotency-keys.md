---
id: ATIP-0043
title: Idempotency keys
status: candidate
requirement: optional
binds: [tool, caller]
wire: atip/2
depends: [ATIP-0007@1.2, ATIP-0021@1.2, ATIP-0022@2.0]
registers: [core-codes, reserved-arguments]
conformance: spec/coverage.json
implemented-in: [packages/atip, crates/atip]
x-level: L2
revisions:
  - {rev: "1.0", date: "2026-12-03", class: major, author: atip-COL, reviewer: Spec2Review, summary: "first numbered draft: how a caller makes a write safe to repeat with a key of its own: `idempotencyKey`, moved from the core without a change of rule"}
  - {rev: "2.0", date: "2026-12-05", class: major, author: atip-COL, reviewer: Pr86Review, summary: "the `message` of `IDEMPOTENCY_KEY_CONFLICT` names no key (ATIP-0006 1.1)"}
  - {rev: "3.0", date: "2026-12-23", class: major, author: atip-COL, reviewer: DryRunKeyReview, summary: "1 step 7: a request that changes nothing, a dry run or a preview, neither reserves its key nor is compared with it (issue #223)"}
  - {rev: "4.0", date: "2026-12-23", class: major, author: atip-COL, reviewer: RefusedKeyReview, summary: "1 step 8: a refused request leaves its key as it found it: a key it reserved is free again, and a key whose outcome is unknown stays reserved (issue #235)"}
  - {rev: "5.0", date: "2026-12-23", class: major, author: atip-COL, reviewer: CoverageReview, summary: "1 step 5: that no new key starts the same work while the outcome is unknown binds the caller; a tool cannot tell that two keys mean the same work"}
  - {rev: "5.1", date: "2026-12-23", class: minor, author: atip-COL, reviewer: CloseReview, status: candidate, summary: "candidate: every MUST names its check in `spec/coverage.json`, or the reason why no program can judge it"}
  - {rev: "5.2", date: "2026-12-24", class: minor, author: atip-COL, reviewer: SpecTextReview, summary: "2.1: an MCP server MAY give the key itself: a fresh one for each request, or one made from the payload and a call identity its embedder knows (1 step 9); a commit of a later remembered plan needs a new key (1 step 1, issue #262)"}
  - {rev: "5.3", date: "2026-12-25", class: minor, author: atip-COL, reviewer: ReplayTextReview, summary: "1 step 3: a repeat may leave out a secret that the tool shows once and does not keep: an OPTIONAL member of `data` whose schema has a string of `format: \"password\"`"}
  - {rev: "5.4", date: "2026-12-30", class: minor, author: atip-COL, reviewer: NeonReview, summary: "2.1: an MCP server that gives the key shows no `idempotencyKey` in `constraints` and no `IDEMPOTENCY_` code about it but the reconciliation code, and gives no key where a constraint would then refuse the call (1 step 9)"}
  - {rev: "5.5", date: "2027-01-02", class: minor, author: atip-COL, reviewer: RequiredKeyReview, summary: "1 step 10: an operation that refuses every call without a key SHOULD declare `idempotencyKey` with `required: true`, and the tool MAY register `IDEMPOTENCY_KEY_REQUIRED` as the finer code of a missing key (ATIP-0002 4.2), listed by every operation that requires the key; 1 step 7: a dry run or a preview is as if without a key for reserving and comparing it only"}
---

# ATIP-0043: Idempotency keys

This specification defines, in the `atip/2` contract, how a caller makes a write safe to repeat with a key of its own.

The key words MUST, MUST NOT, REQUIRED, SHOULD, SHOULD NOT, RECOMMENDED, MAY and OPTIONAL are to be read as in BCP 14 (RFC 2119, RFC 8174) when, and only when, they appear in all capitals.

## 1. Idempotency keys (`idempotencyKey`)

An operation whose work another process completes, or whose reply can be lost after its effect, SHOULD declare the
reserved argument `idempotencyKey` (ATIP-0019 4.1); when `idempotencyKey` is given, the call is replay-safe:

1. **Scope and binding.** An `idempotencyKey` is scoped to the tool, the operation id, the resolved `meta.context` and,
   where there is one, the authenticated caller (ATIP-0007 2.1). It is bound to a fingerprint of the payload: the normalised
   input document without `idempotencyKey`. A commit that used a remembered plan (ATIP-0041 1.6) has no `planDigest` in
   its payload: a commit of a later preview is new work, and needs a new key.
2. **Reservation.** The key is reserved atomically as a precondition (ATIP-0002 3.1) before work begins, so concurrent requests
   with the same key and payload start the work only once.
3. **Replay.** A repeat with the same key and the same payload makes no new effect and returns the first request's
   answer (including an accepted async answer with the same `meta.work.id` while the work runs).
   A secret that the tool shows once and does not keep, such as an invitation code, cannot be returned again. The
   output schema declares its string with `format: "password"` (OpenAPI Format Registry), and a repeat MAY leave out an
   OPTIONAL member, at any depth of `data`, that is or holds such a string. The rest of the answer is the first one's.
4. **Conflict.** A repeat with the same key and a different payload is refused with `IDEMPOTENCY_KEY_CONFLICT`, `field`
   `"/idempotencyKey"`; its `message` names no key (ATIP-0006 1.1).
5. **Reconciliation.** If the outcome of the first request is unknown when a repeat arrives, the tool MUST attempt to
   reconcile with the system that holds the effect. If it still cannot determine the outcome, it refuses with a
   registered code of its own whose condition is `REQUIRED` (such as `RECONCILIATION_REQUIRED`, `refused: true`,
   `retryable: false`), with `hint` or `meta.next` naming a durable inspection operation; the key remains reserved,
   and a caller MUST NOT start the same work under a new key meanwhile. An operation that declares `idempotencyKey` and whose
   `idempotency` is not `"replay-safe"` therefore lists such a code in its `errors` (ATIP-0022 5.2). The one exception is an
   operation whose `idempotency` is `"replay-safe"`: because repeating it makes no further effect (ATIP-0008 3), it MAY run the
   work again on such a repeat instead of reconciling, and then needs no such code. The exception allows only the
   second run: the key stays reserved and bound to its payload throughout, so a repeat with a different payload is still
   refused under step 4 without starting any work, and concurrent repeats with the same payload start the second run
   only once (step 2).
6. **Retention.** Keys are retained at least until their work finishes; callers MUST NOT reuse a key for new work after
   its documented retention window.
7. **No effect, no key.** A request that changes nothing by its arguments, a dry run (ATIP-0042 1) or a preview
   (ATIP-0041 1.1), neither reserves its key nor is compared with one: for these two it is as if it gave none. An
   operation that requires a key (step 10) requires it of such a request too, and the one it gives is then that key. The
   same key then starts the work the caller tried out.
8. **Refusal.** A request that is refused (`error.refused: true`) leaves its key as it found it, since nothing happened:
   a key it reserved is free again and bound to no payload, and a key whose outcome is unknown stays reserved (step 5).
9. **A key the MCP server gives.** An MCP server MAY give the key itself. It then leaves `idempotencyKey` out of what
   it shows on MCP (`schema` answers, listings and input schemas, ATIP-0025 2.1), so that a given one is an unknown
   argument, and it keeps steps 1 to 8 with a key of its own. Its operation documents say nothing of the key either, and
   the server judges the constraints they state. The name leaves `constraints`: an `atLeastOne` that names it goes, since
   the server's key meets it; an `atMostOne` or `exactlyOne` that names it keeps its other names as an `atMostOne`, and
   goes with fewer than two; a `requires` or `forbids` goes when its `if` names it or nothing else is in its list; of two
   rules that then read alike, the first stays. `required` of `Input` and the `rejects` documents leave the key out too.
   A code of `errors` that begins `IDEMPOTENCY_` and that no constraint or validator of the document names goes, but for
   the one the operation answers when it cannot reconcile a repeat (step 5): a call delivered again can answer it. The
   server gives every request it receives a fresh key, but for one that a constraint of the operation, judged over the
   arguments given and the key (ATIP-0023 1.1), would then refuse: such a request MUST run without a key. Only its
   embedder (ATIP-0041 1.6) may know an identity of the call that is never used again; the identity comes from the
   embedder, not from the request's `params._meta`. The server may then make the key from that identity, the operation
   id and the payload, so that the same call delivered twice runs once. A changed payload is then another key, and a
   caller that sent no key is never answered `IDEMPOTENCY_KEY_CONFLICT`. The server MUST NOT give two calls one key
   unless it knows they are one call delivered again; the JSON-RPC `id`, which MCP asks to differ only from those of the
   requests still unanswered, is no such identity. Without one a redelivery is not recognised, as it is not when a
   caller makes up a new key: a caller of such a server cannot repeat a call under its key, has neither the replay of
   step 3 nor the reconciliation of step 5, and reads what happened before it calls again. HTTP and the CLI are
   unchanged. A tool with such a server declares contract version `2.1` (ATIP-0004 2.4).
10. **An operation that needs a key.** An operation that refuses every call without a key, a dry run or a preview among
   them, SHOULD declare `idempotencyKey` in full with `required: true` (ATIP-0019 5.1), so that its documents and the
   clients made from them ask for it. The tool MAY register `IDEMPOTENCY_KEY_REQUIRED` as the finer code of ATIP-0002 4.2
   for the missing key. A tool that answers a missing key with that code lists it in the `errors` of every operation
   that requires the key, because ATIP-0002 4.2 allows a finer code only for a situation the tool never reports as
   `INPUT_INVALID`. A missing key is then that code, with `field` `"/idempotencyKey"`, in place of `INPUT_INVALID` with
   reason `MISSING_ARGUMENT`, alone or as an item of `details`. Other missing arguments, and the order in which problems
   are reported (ATIP-0024 1.1 step 2), are unchanged.
