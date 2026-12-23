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

# A caller copies no plan digest, and an MCP caller makes up no idempotency key

Source: spec/ATIP-0041-preview-commit.md#1-preview-and-commit, spec/ATIP-0043-idempotency-keys.md#1-idempotency-keys-idempotencykey, spec/ATIP-0008-effects.md#2-operations-that-make-no-effect, spec/ATIP-0025-binding-projection.md#2-the-catalog-of-a-binding, spec/ATIP-0004-versions.md#2-versions; issue monotide-haus/atip#262.

## Intent

A destructive operation previews, then commits with the preview's `planDigest`, and the caller copies 71 characters from one answer into the next request. A keyed write asks the caller to make up an `idempotencyKey`. A caller that is a language model cuts such values short, takes them from another answer or invents them. Both values are ones a machine can hold.

## Desired outcome

==**With contract version 2.1, a tool can commit the plan it last showed a party without being sent the digest, and an MCP server can give the idempotency key itself.**== Both are choices of the tool. An operation or server that uses neither behaves as before and declares 2.0.

## User flow

- **F1:** A tool author declares that a destructive operation remembers plans → the tool declares 2.1.
- **F2:** A party the host names previews → sends `commit: true` without `planDigest` → the plan it was shown runs.
- **F3:** That party has previewed nothing, has already committed, or the plan changed → sends the commit → is refused and nothing changes.
- **F4:** A CLI caller previews and commits in two processes of one session → the second finds what the first remembered.
- **F5:** An author turns on key filling for MCP → a caller sees no `idempotencyKey` → each request gets a key of its own.
- **F6:** An author runs `atip check` → the checker accepts both behaviours and probes the refusals.

## Step detail

### F1 The declaration

The operation document gains one OPTIONAL member, on `destructive` operations only: `planMemory`, an object. On the CLI it holds `directory`, REQUIRED there: where the tool keeps what it remembers, in the tool's own state or under a repository's `.git/`, never a tracked file. On HTTP and MCP the object is empty; `directory` is one of the CLI-only attributes of ATIP-0025 2.1.

A tool with such an operation declares `meta.contractVersion` `"2.1"` on every binding. A 2.0 caller ignores the unknown member (ATIP-0005 1.1). A `planDigest` it sends still wins and `data.planDigest` stays.

### F2 What is remembered and used

What is remembered belongs to the party that reads the answers, not to the credential it shows. The host names that party with a session identity, on HTTP, MCP and CLI alike, finer than the authenticated caller. No tool takes it from an argument or a default. **Without such an identity nothing is remembered and the digest is asked for as today.** A shared credential alone is never enough. A stdio connection counts only where the host says it has one party. On the CLI the host gives the identity in an environment variable the tool documents.

Only the digest is kept, under the operation, the resolved `meta.context`, the normalised arguments, the authenticated caller and the party. The arguments leave out `commit`, `planDigest`, `limit`, `cursor`, `all`, `fields` (ATIP-0041 1.5: they change no plan) and `idempotencyKey` (ATIP-0043 1 step 7).

- A later successful preview by the same party replaces the note, since that party saw it.
- A request with `cursor` never changes the note.
- A commit that started, its digest matched and its work entered, consumes the note whatever its outcome. The next commit needs a new preview.
- A refused or failed preview changes nothing.

`commit: true` without `planDigest` uses the note, and a given `planDigest` wins. No limit of time or number applies.

ATIP-0041 1.4 says: what authorises is `commit: true` together with the digest of a plan shown to that party, sent or remembered.

Writing and consuming the note are not effects (ATIP-0008 2.1). In the input document `planDigest` still requires `commit`; `commit` no longer requires `planDigest` (ATIP-0041 1.3).

**The commit step.** A preview whose digest is now the party's note leaves `planDigest` out of `meta.next[0]`; any other preview keeps it. A model copies from that step, so leaving the digest out is the point of the change. This departs from the issue, whose step keeps the digest. A caller that runs the step gets the plan it was last shown or a refusal, never a plan it was not shown. ATIP-0025 1.1 names the difference this makes between two answers to one request. The checker's rule that the step repeats `data.planDigest` changes with it (F6).

### F3 Refusals

With nothing remembered, `commit: true` without `planDigest` is refused as today: `INPUT_INVALID`, reason `CONSTRAINT`, `field` `/planDigest`. A plan that changed since the preview is `PLAN_STALE` with the fresh preview step, as today. A repeat of a keyed commit is still answered from its key (ATIP-0043 1 step 3), before any note is looked up.

### F4 Library

`@monotide/atip` takes `planMemory` in the operation's declaration, a store interface beside the idempotency store, and two implementations: in memory (the default of a server) and in files (what the CLI needs, one process per call). The host gives the session identity to the CLI, the HTTP handler and the MCP handler. The Rust crate serves no destructive operation, so it gets the catalog member and the constraint rule only.

### F5 Key filled by the MCP server

A tool declares that its MCP server fills keys; it then declares 2.1. On MCP the `idempotencyKey` argument is absent from `schema` answers, listings and input schemas, so a given one is an unknown argument. HTTP and CLI are unchanged: their callers still make up keys. ATIP-0025 1.1 names the difference.

The server gives every request it receives a fresh key. Only a host that knows an identity of the call that is never used again may give that instead, and then a call delivered twice runs once. A server MUST NOT give two calls one key unless it knows they are one call delivered again. The JSON-RPC `id` is no such identity: MCP `2026-07-28` requires it to differ only from the requests still unanswered. So without a host identity a redelivery is not recognised, as it is not today when a model makes up a new key.

### F6 Checker

For an operation with `planMemory`, `L2.destructive-preview` leaves out changes under `directory`; `L0.refusal-effects` does not. The preview rule lets the commit step leave `planDigest` out, and a step that has one still equals `data.planDigest`. New probes, on the CLI: commit with no preview, commit after a preview, a second commit without a new preview, commit after the state changed, commit after a preview of another session, and commit with the session variable unset. The fixture names that variable. The `directory` must lie inside the run's scratch tree. The catalog rules accept one-way `requires`, and parity accepts the argument missing on a filling MCP server. A redelivery is not probed: only a host knows the identity of a call.

## Specifications and the minor

| Specification | Revision | What changes |
| --- | --- | --- |
| `ATIP-0008` | 2.2 | Writing and consuming the note are not effects; `planMemory` only on a destructive operation. |
| `ATIP-0022` | 1.3 | The member `planMemory`. |
| `ATIP-0025` | 1.3 | `directory` is CLI-only, a filled `idempotencyKey` is absent from MCP, the commit step may differ. |
| `ATIP-0039` | 2.2 | A server that gives keys takes no `idempotencyKey`. |
| `ATIP-0041` | 3.2 | 1.1 the commit step, 1.3 the pairing, 1.4 what authorises, 1.6 the remembered plan. |
| `ATIP-0043` | 5.2 | 1 step 9, a key the MCP server gives. |

This is a minor (ATIP-0004 2.1). It adds one OPTIONAL member and a MAY. The sentences of ATIP-0041 and ATIP-0008 that it loosens stay as they were for every operation without that member, and for every server that gives no key. No tool that passes the checks of 2.0 fails them, and nothing changes for a tool that uses neither.

## Acceptance

- A party previews, then commits without the digest: that plan commits, on HTTP, MCP and CLI. **Fails:** another party's preview is used.
- Party A previews, the state changes, party B with the same credential previews, A commits: `PLAN_STALE`, nothing changes. **Fails:** B's plan runs.
- A commit without digest and without preview, or without a session identity, is refused and changes nothing. **Fails:** it runs, or writes a note.
- A second commit without a new preview is refused. **Fails:** one preview runs twice.
- A refused or failed preview, and a request with `cursor`, leave the note as it was.
- On a filling MCP server two requests with the same `id` and arguments run twice. With a host identity of the call, the same call delivered twice runs once. **Fails:** two calls are answered with one answer.
- A tool that declares neither answers byte for byte as before, `contractVersion` `"2.0"`.

## Questions and assumptions

- Assumed: the host's session identity names one party. A tool cannot check that.
- Assumed: 2.1 stays open; a tool may declare it before its list is closed (ATIP-0004 5.2).

## Out of scope

- Closing the minor 2.1.
- How `planDigest` is computed.
- Keys filled on HTTP or CLI, and CLI batches.
