---
touches: []
---

# An operation that needs an idempotency key says so, and answers a missing one with its own code

Source: spec/ATIP-0043-idempotency-keys.md#1-idempotency-keys-idempotencykey, spec/ATIP-0002-errors.md#4-core-codes, spec/ATIP-0024-request-processing.md#1-processing-order

## Intent

Some operations take no request without an idempotency key. Their tool has an error code of its own for a request that lacks it, because a caller recovers by making a key. Today both libraries answer any missing required argument with the general input error. A tool author who wants the own code therefore declares the key optional, and every document and generated client then says that it may be left out.

## Desired outcome

- ==**A tool author declares the key required and keeps the tool's own code for its absence.**==
- The documents of the operation and the generated client ask for the key.
- A tool that does not list the code answers as before.
- The TypeScript package and the Rust crate answer alike.

## User flow

==**A caller who forgets the key learns it from the tool's own code, and a generated client does not let the caller forget it.**==

1. F1 A caller sends a request without the key → sees the tool's own code pointing at the key → sends it with a key and the operation runs.
2. F2 A caller sends a request with several problems → sees each problem with its own code → corrects them in one pass.
3. F3 A developer reads the documents of the operation or generates a client → sees that the key is required → cannot compile a call without it.
4. F4 An agent calls the operation through an MCP server → is asked for a key only where that server does not give one → the operation runs.
5. F5 A tool author runs the conformance checker over such a tool → sees the own code accepted for the missing key → keeps the claimed level.

## Step detail

### F1

User names: `idempotencyKey`, `IDEMPOTENCY_KEY_REQUIRED`, `INPUT_INVALID`, `MISSING_ARGUMENT`, `details`, `errors`.

- ==**The own code applies when the operation requires `idempotencyKey` and its `errors` lists the registered code `IDEMPOTENCY_KEY_REQUIRED`.**==
- The refusal points at the missing key and has no reason.
- HTTP answers 400. The CLI exits 2, as for any refusal.
- Without the code in `errors` the answer stays `INPUT_INVALID` with reason `MISSING_ARGUMENT`, which HTTP answers 422.
- A dry run and a preview need the key too, since the operation refuses every request without one.

### F2

- The order of the problems does not change: missing arguments, then unknown ones, then wrong values.
- The first problem gives the refusal its code, reason and pointer. `details` lists every problem with its own code and reason.
- In a CLI batch, the refusal points into the item that lacks the key, and no item runs.
- No value that the caller sent is repeated.

### F3

- The operation document, its input schema and the header parameter of the OpenAPI document mark the key required.
- The MCP tool list names operations and never their arguments; an agent reads the operation document.
- The specification gains one step that recommends the declaration and allows the code. The contract version stays.

### F4

- A server that gives the key shows neither the argument nor the code, and runs a request without one.
- A server that does not give it answers the own code.

### F5

- The checker accepts the own code at the required key the request lacks.
- It still refuses that code at any other argument the request lacks, required or optional.

## Acceptance

==**Both libraries give the same refusal for the same request.**==

- F1: a request without the key gets the own code, 400 and exit 2, and nothing runs; with the key it runs. Failure path: an operation that does not list the code answers as before.
- F2: behind another problem the key is an item with its own code; ahead of others it gives the code and the others keep theirs. Failure path: a batch item without the key stops the batch before any item runs, and a secret sent in a wrong value is nowhere in the answer.
- F3: the documents of every binding mark the key required. Failure path: a call without the key does not compile.
- F4: a server that gives the key names it nowhere and runs the request. Failure path: a server that does not give it answers the own code.
- F5: a recorded refusal with the own code passes the checker. Failure path: the same code at any other argument the request lacks fails it.

## Questions and assumptions

- Assumption: the specification recommends the declaration (SHOULD) and does not demand it, because a demand that a conforming tool can fail would be a major revision.
- Assumption: no decision record is needed, since earlier steps of the same section had none.
- Assumption: the checker is part of this change. Without it a tool that follows the new step fails its level.

## Out of scope

- An own code for any other missing argument.
- A ready-made required key in the libraries: an author declares the field in full, as for any changed reserved argument.
- A new contract version.

Approved: journey 2027-01-02T05:47:54Z (approval) — "clean plan review: round 2 approve, no open blocker (review 01MBAF0VCK0F7HWQM62VF1MBGG)" (delegated to orchestrator atip-owner under policy sha256:60e6e1de0647e6bb15592b16198c1182bb0390657b214a7a6b66e99a76b664c5 after review 01MBAF0VCK0F7HWQM62VF1MBGG) (code tree 8881c71a07cab97c5d0adc255f05c7713c9981f4) (brief sha256:4ebadaf5946258b5bdd293616f79591845397e00bd6b25203b6d627c9a425075)
