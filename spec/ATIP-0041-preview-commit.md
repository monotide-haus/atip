---
id: ATIP-0041
title: Preview and commit
status: candidate
requirement: mandatory
binds: [tool]
wire: atip/2
depends: [ATIP-0021@1.2, ATIP-0023@1.1]
registers: [core-codes, reserved-arguments]
conformance: spec/coverage.json
implemented-in: [packages/atip, crates/atip]
x-level: L2
revisions:
  - {rev: "1.0", date: "2026-12-03", class: major, author: atip-COL, reviewer: Spec2Review, summary: "first numbered draft: how a destructive operation previews its plan and commits only that plan: `commit`, `planDigest`, `PLAN_STALE`, moved from the core without a change of rule"}
  - {rev: "2.0", date: "2026-12-05", class: major, author: atip-COL, reviewer: Pr86Review, summary: "paging a plan: `limit`, `cursor`, `all` and `fields` on a preview or a commit shape only what the answer lists; a commit carries out the whole plan its `planDigest` covers, and accepts the cursor its commit step repeats (issue #90)"}
  - {rev: "3.0", date: "2026-12-05", class: major, author: atip-COL, reviewer: Pr86Review, summary: "the fresh preview step that PLAN_STALE leads meta.next with is the first page of the new plan: it drops the cursor of the commit request as it drops commit and planDigest, and keeps limit, all and fields"}
  - {rev: "3.1", date: "2026-12-23", class: minor, author: atip-COL, reviewer: CloseReview, status: candidate, summary: "candidate: every MUST names its check in `spec/coverage.json`, or the reason why no program can judge it"}
---

# ATIP-0041: Preview and commit

This specification defines, in the `atip/2` contract, how a destructive operation previews its plan and commits only that plan.

The key words MUST, MUST NOT, REQUIRED, SHOULD, SHOULD NOT, RECOMMENDED, MAY and OPTIONAL are to be read as in BCP 14 (RFC 2119, RFC 8174) when, and only when, they appear in all capitals.

## 1. Preview and commit

1.1. **Preview by default.** A `destructive` operation declares the reserved control arguments `commit` and
`planDigest` (ATIP-0019 4.1). Invoked without `commit` (or with `commit: false`), it computes the execution plan, changes
nothing (ATIP-0008 2), and succeeds (`ok: true`) with:

- `data.planDigest`: a non-empty string digest of the plan (1.2);
- `data.effects`: a description of every effect the commit would make, specific enough for a caller or user to decide;
- `data.committed`: `false`;
- `meta.next[0]`: the exact commit step, calling the same operation with the same normalised arguments plus
  `"commit": true` and `"planDigest": "<data.planDigest>"`.

A destructive operation MUST NOT take a secret argument, because `meta.next[0]` echoes the arguments.

1.2. **Plan digest.** `planDigest` covers the planned effects and every input that determines them (arguments, target
state, file contents). It is opaque to callers and bound to state rather than wall-clock time. When the tool computes
the digest locally, it SHOULD be `"sha256:"` followed by the lower-case hexadecimal SHA-256 of the plan's RFC 8785 JSON
Canonicalization Scheme (JCS) representation. When a remote backend computes the plan and digest, the tool passes that
digest through.

1.3. **Commit.** `commit` and `planDigest` require each other (declared as `requires` constraints in the operation
document; supplying one without the other is refused with `INPUT_INVALID` or the constraint's code). When both
`commit: true` and `planDigest` are given, the operation recomputes the plan:

- If the recomputed digest differs from `planDigest`, the operation refuses with `PLAN_STALE`, `field` `"/planDigest"`,
  changes nothing, and leads `meta.next` with a fresh preview step (the same arguments without `commit`, `planDigest` and `cursor`: the
  first page of the new plan, since a cursor of the plan that is gone resumes nothing, ATIP-0028 1.2).
- If the digest matches, the operation carries out that exact plan and succeeds with `data.committed: true`.

A tool whose plan can change between the digest check and the effects MUST detect the change per effect or hold a lock;
a change detected after some effects have already occurred is reported as a stop part-way (ATIP-0002 3.2, with `reason:
"PLAN_STALE"`). When the backend cannot recompute the plan to verify `planDigest`, the operation MUST refuse (`refused:
true`) with a code of its own rather than acting unchecked.

1.4. **Sole authorisation.** Nothing other than `commit: true` with a matching `planDigest` authorises a destructive
operation on any binding: no other argument, request header, environment variable or interactive
prompt. An operation that only a human may run SHOULD refuse automated callers with a `DENIED` code and a `hint` for the
person.

1.5. **Paging a plan.** When an operation pages the effects of its plan (ATIP-0028), `limit`, `cursor` and `all` on a
preview or on a commit shape only which effects the answer lists, and `fields` only which of their members it shows. A
commit MUST carry out the whole plan its `planDigest` covers, never only the effects it lists. The commit step in
`meta.next[0]` of a preview repeats these controls as the request that the preview answers gave them, its `cursor`
included, and the operation MUST accept that cursor on the commit (ATIP-0028 1.2).
