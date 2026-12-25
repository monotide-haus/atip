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
  - {rev: "3.2", date: "2026-12-24", class: minor, author: atip-COL, reviewer: SpecTextReview, summary: "2.1: an operation that declares `planMemory` remembers the plan it last showed a party, and that party may commit without `planDigest` (1.6); what authorises is `commit: true` with the matching digest (1.4) (issue #262)"}
  - {rev: "3.3", date: "2026-12-24", class: minor, author: atip-COL, reviewer: SpecTextReview, summary: "2.1: an MCP server MAY leave `planDigest` out of what it shows a connection whose party it knows, for the operations that declare `planMemory` (1.7, issue #267)"}
  - {rev: "3.4", date: "2026-12-25", class: minor, author: atip-COL, reviewer: ReplayTextReview, summary: "1.3: the two arguments imply that each requires the other, so the operation document need not list the relation in `constraints`"}
---

# ATIP-0041: Preview and commit

This specification defines, in the `atip/2` contract, how a destructive operation previews its plan and commits only that plan.

The key words MUST, MUST NOT, REQUIRED, SHOULD, SHOULD NOT, RECOMMENDED, MAY and OPTIONAL are to be read as in BCP 14 (RFC 2119, RFC 8174) when, and only when, they appear in all capitals.

## 1. Preview and commit

1.1. **Preview by default.** A `destructive` operation declares the reserved control arguments `commit` and
`planDigest` (ATIP-0019 4.1). Invoked without `commit` (or with `commit: false`), it computes the execution plan, changes
nothing (ATIP-0008 2), and succeeds (`ok: true`) with:

- `data.planDigest`: a non-empty string digest of the plan (1.2), but for the case that 1.7 states;
- `data.effects`: a description of every effect the commit would make, specific enough for a caller or user to decide;
- `data.committed`: `false`;
- `meta.next[0]`: the exact commit step, calling the same operation with the same normalised arguments plus
  `"commit": true` and `"planDigest": "<data.planDigest>"`, but for the case that 1.6 states.

A destructive operation MUST NOT take a secret argument, because `meta.next[0]` echoes the arguments.

1.2. **Plan digest.** `planDigest` covers the planned effects and every input that determines them (arguments, target
state, file contents). It is opaque to callers and bound to state rather than wall-clock time. When the tool computes
the digest locally, it SHOULD be `"sha256:"` followed by the lower-case hexadecimal SHA-256 of the plan's RFC 8785 JSON
Canonicalization Scheme (JCS) representation. When a remote backend computes the plan and digest, the tool passes that
digest through.

1.3. **Commit.** `planDigest` requires `commit`, and `commit` requires `planDigest` unless the operation remembers its
plan (1.6). The two reserved arguments imply both relations: the operation document need not list them in `constraints`,
and MAY, to give one a `code` or a `help`. Supplying an argument without the one it requires is refused with
`INPUT_INVALID`, reason `CONSTRAINT`, or the constraint's code. When `commit: true` is given and a `planDigest`
is given or remembered, the operation recomputes the plan:

- If the recomputed digest differs from `planDigest`, the operation refuses with `PLAN_STALE`, `field` `"/planDigest"`
  (`"/commit"` where the digest came from the note of 1.6),
  changes nothing, and leads `meta.next` with a fresh preview step (the same arguments without `commit`, `planDigest` and `cursor`: the
  first page of the new plan, since a cursor of the plan that is gone resumes nothing, ATIP-0028 1.2).
- If the digest matches, the operation carries out that exact plan and succeeds with `data.committed: true`.

A tool whose plan can change between the digest check and the effects MUST detect the change per effect or hold a lock;
a change detected after some effects have already occurred is reported as a stop part-way (ATIP-0002 3.2, with `reason:
"PLAN_STALE"`). When the backend cannot recompute the plan to verify `planDigest`, the operation MUST refuse (`refused:
true`) with a code of its own rather than acting unchecked.

1.4. **Sole authorisation.** What authorises a destructive operation, on any binding, is `commit: true` with the matching
digest, sent as `planDigest` or remembered for that party (1.6): no other argument, request header, environment variable
or interactive prompt does. An operation that only a human may run SHOULD refuse automated callers with a `DENIED` code
and a `hint` for the person.

1.5. **Paging a plan.** When an operation pages the effects of its plan (ATIP-0028), `limit`, `cursor` and `all` on a
preview or on a commit shape only which effects the answer lists, and `fields` only which of their members it shows. A
commit MUST carry out the whole plan its `planDigest` covers, never only the effects it lists. The commit step in
`meta.next[0]` of a preview repeats these controls as the request that the preview answers gave them, its `cursor`
included, and the operation MUST accept that cursor on the commit (ATIP-0028 1.2).

1.6. **Remembered plan.** A `destructive` operation MAY declare `planMemory` in its operation document (ATIP-0022 5.1).
The tool then keeps the digest of the plan it last showed a party, and that party may commit without sending it. A tool
with such an operation declares contract version `2.1` (ATIP-0004 2.4).

- **The party** is the one that reads the answers. It is named by a session identity finer than the authenticated caller
  (ATIP-0007 2.1). The identity comes from the **embedder**, the program that embeds the server or runs the tool, and
  from nothing in the request, its `params._meta` included. On the CLI the embedder sets an environment variable that
  the tool documents. The tool MUST NOT take it from an argument, a credential or a default, and without it remembers
  nothing. A shared credential alone is never such an identity. An MCP connection over stdio is one only where the
  embedder says it has one party.
- **The note** holds only the digest. Its key is the operation id, the resolved `meta.context`, the authenticated
  caller, the party, and the normalised arguments without `commit`, `planDigest`, `limit`, `cursor`, `all`, `fields`
  and `idempotencyKey`. A successful preview writes it and replaces an earlier one, since the party saw the later plan.
  A preview with `cursor`, a refused preview and a failed preview MUST NOT change it.
- **Taking the note.** A commit whose digest matched takes the note, also a commit that carries a `cursor`. It takes it
  as its work begins, in one step, so that two commits cannot use one preview. The note is consumed whatever the
  outcome: the next commit needs a new preview. The note is state the tool stores, not a session of the protocol
  (ATIP-0012 1.1).
- **The commit.** `commit: true` without `planDigest` uses the note, and a `planDigest` that is given wins. No limit of
  time or number applies. With no note the commit is refused with `INPUT_INVALID`, reason `CONSTRAINT`, `field`
  `"/planDigest"` (but for 1.7), and nothing changes; so is a commit that finds the note taken by another. A digest from the note that
  no longer fits is `PLAN_STALE` (1.3) with `field` `"/commit"`, since the request has no `planDigest`. A repeat under a
  used `idempotencyKey` is answered from the key (ATIP-0043 1 step 3) before any note is looked up.
- **The commit step.** `meta.next[0]` of a preview leaves `planDigest` out exactly when the party's note then holds that
  preview's digest. `data.planDigest` stays either way, unless 1.7 leaves it out. A caller that runs the step gets the
  plan it was last shown, or a refusal.
- **The CLI.** The note is kept in the directory `planMemory.directory` names, in the tool's own state or under a
  repository's `.git/`, never in a tracked file. A `directory` that begins with `.git/` lies in the git directory of the
  repository around the directory the tool runs in; in a linked worktree `.git` is a file that names it. Where the
  directory cannot hold a note, nothing is remembered, and a commit with its digest still runs.

1.7. **A digest the party is not shown.** A party whose plan is remembered never has to send a digest, so an MCP server
that knows the party of a connection (1.6) MAY leave `planDigest` out of what that connection is shown of the
operations that declare `planMemory`:

- its `schema` answers list no `planDigest` argument for them (arguments, the constraints that name it, `examples` and
  the `Input` schema), and their report schemas do not require the member `planDigest`;
- a preview whose commit step leaves `planDigest` out answers no `data.planDigest`. A preview whose step keeps it (1.6)
  MUST keep `data.planDigest` too, since nothing else can commit that plan;
- a refusal names no digest that the caller did not send: a commit without `planDigest` for which no plan was shown, or
  whose shown plan changed, is refused at `field` `"/commit"`, and its `message`, `hint` and `expected` do not name
  `planDigest`.

The server still takes the argument: a caller that sends it all the same is answered as 1.4 and 1.6 say, and a given
digest wins. A server MUST NOT leave anything out where it knows no party. What is made for more than one connection,
or kept to be read by others (`tools/list`, `server/discover`, guides, a `schema` answer that a gateway or a cache
shares), is made for no party and keeps the member. HTTP and the CLI are unchanged.
