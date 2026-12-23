---
touches: []
waive:
  - rule: prose.code-citation
    section: outcome
    reason: "Member names and codes are the contract terms a tool author writes."
  - rule: prose.code-citation
    section: flow
    reason: "Argument names and codes are what a caller sends and reads."
  - rule: prose.code-citation
    section: detail
    reason: "Member names, codes and sections are the contract being changed."
  - rule: prose.code-citation
    section: acceptance
    reason: "Codes and member names are what the checks observe."
  - rule: prose.code-citation
    section: questions
    reason: "Each assumption is about a named member or section."
  - rule: prose.length
    section: detail
    reason: "Two additions to the contract, each with its rules, its library surface and its checks."
  - rule: prose.length
    section: brief
    reason: "Two additions to the contract, each with its rules, its library surface and its checks."
---

# A caller copies no plan digest and makes up no idempotency key

Source: spec/ATIP-0041-preview-commit.md#1-preview-and-commit, spec/ATIP-0043-idempotency-keys.md#1-idempotency-keys-idempotencykey, spec/ATIP-0008-effects.md#2-operations-that-make-no-effect, spec/ATIP-0025-binding-projection.md#2-the-catalog-of-a-binding, spec/ATIP-0004-versions.md#2-versions; issue monotide-haus/atip#262.

## Intent

A destructive operation previews, then commits with the preview's `planDigest`, and the caller copies 71 characters from one answer into the next request. A keyed write asks the caller to make up an `idempotencyKey`. A caller that is a language model cuts such values short, takes them from another answer or invents them. Both values are ones a machine already holds.

## Desired outcome

==**With contract version 2.1, a tool can commit the plan its caller last previewed without being sent the digest, and an MCP server can give the idempotency key itself.**== Both are choices of the tool. An operation or server that uses neither behaves as before and declares 2.0.

## User flow

- **F1:** A tool author declares that a destructive operation remembers plans → the tool declares 2.1.
- **F2:** A caller previews → sends `commit: true` without `planDigest` → the previewed plan runs.
- **F3:** The caller has previewed nothing, or the plan changed → sends the commit → is refused and nothing changes.
- **F4:** A CLI caller previews and commits in two processes of one session → the second finds what the first remembered.
- **F5:** An author turns on key filling for MCP → a caller sees no `idempotencyKey` → a call delivered twice runs once.
- **F6:** An author runs `atip check` → the checker accepts both behaviours and probes the refusals.

## Step detail

### F1 The declaration

The operation document gains one OPTIONAL member, on `destructive` operations only: `planMemory`, an object. On the CLI it holds `directory`, REQUIRED there: where the tool keeps what it remembers, in the tool's own state or under a repository's `.git/`, never a tracked file. On HTTP and MCP the object is empty; `directory` is one of the CLI-only attributes of ATIP-0025 2.1.

A tool with such an operation declares `meta.contractVersion` `"2.1"` on every binding. A 2.0 caller ignores the unknown member (ATIP-0005 1.1) and keeps working, since a `planDigest` it sends still wins and `data.planDigest` stays. A caller that read the digest out of `meta.next` no longer finds it there.

### F2 What is remembered and used

Only the digest of the last successful preview, under a key of the operation, the resolved `meta.context`, the normalised arguments and the caller. The arguments leave out `commit` and `planDigest`, the listing controls `limit`, `cursor`, `all` and `fields` (ATIP-0041 1.5: they change no plan), and `idempotencyKey` (a preview neither reserves nor compares one, ATIP-0043 1 step 7).

The caller is the authenticated caller. On the CLI it is the session identity the tool documents. An HTTP or MCP deployment with no authenticated caller remembers nothing, except an MCP server over stdio, which has one caller.

`commit: true` without `planDigest` uses the remembered digest, and a given `planDigest` wins. No limit of time or number applies: the digest is bound to the state, so an old one that no longer fits is `PLAN_STALE`.

A preview that remembered leaves `planDigest` out of the commit step in `meta.next[0]`; one that could not remember (no caller identity) keeps it. `data.planDigest` stays either way.

Writing the note is not an effect (ATIP-0008 2.1). This holds for a successful preview alone: a refusal, a dry run and a failed preview write nothing.

In the input document, `planDigest` still requires `commit`; `commit` no longer requires `planDigest` (ATIP-0041 1.3, 1.4).

### F3 Refusals

With nothing remembered, `commit: true` without `planDigest` is refused as today: `INPUT_INVALID`, reason `CONSTRAINT`, `field` `/planDigest`. A plan that changed since the preview is `PLAN_STALE` with the fresh preview step, as today.

### F4 Library

`@monotide/atip` takes `planMemory` in the operation's declaration, a store interface beside the idempotency store, and two implementations: in memory (the default of a server) and in files (what the CLI needs, one process per call). The CLI takes the session identity from the host. The Rust crate serves no destructive operation, so it gets the catalog member and the constraint rule only.

### F5 Key filled by the MCP server

A tool declares that its MCP server fills keys; it then declares 2.1. On MCP the `idempotencyKey` argument is absent from `schema` answers, listings and input schemas, so a given one is an unknown argument. HTTP and CLI are unchanged, and ATIP-0025 1.1 names the difference.

The value is made from the identity of the connection, which the host gives, the JSON-RPC `id` and the call itself (operation and arguments). The call is included because MCP `2026-07-28` requires an id to be distinct only from requests still unanswered: a later call that reuses an id must not receive an earlier call's answer. A server that cannot tell its connections apart MUST NOT fill keys. A caller MUST NOT reuse an id for the same call it means to run again.

### F6 Checker

For an operation with `planMemory`, `L2.destructive-preview` leaves out changes under `directory`; `L0.refusal-effects` and the dry run do not. New probes: commit with no preview, commit after a preview, commit after the state changed, and commit after a preview of another session, which the fixture names with an environment variable. The `directory` must lie inside the run's scratch tree. The catalog rules accept one-way `requires`, and parity accepts the argument missing on a filling MCP server. A call repeated with one id is not probed: the MCP driver is being rewritten in another branch and is not touched.

## Acceptance

- A preview then a commit without digest commits that plan, on HTTP, MCP and CLI. **Fails:** another caller's preview is used.
- A commit without digest and without preview is refused and changes nothing. **Fails:** it runs, or writes a note.
- After the state changed, that commit is `PLAN_STALE`. **Fails:** the new plan runs unseen.
- A refused, dry or failed preview leaves the store as it was.
- On a filling MCP server the same request delivered twice runs once, and a different call with the same id runs. **Fails:** it is answered with the first call's answer.
- A tool that declares neither answers byte for byte as before, `contractVersion` `"2.0"`.

## Questions and assumptions

- Assumed: two sessions of one authenticated HTTP caller share what is remembered. The digest still binds to the state, so neither can commit a plan that changed.
- Assumed: 2.1 stays open; a tool may declare it before its list is closed (ATIP-0004 5.2).
- Assumed: a successful commit removes nothing. A repeat meets a changed state, or repeats the plan its caller saw.

## Out of scope

- Closing the minor 2.1.
- How `planDigest` is computed.
- Keys filled on HTTP or CLI, and CLI batches.
