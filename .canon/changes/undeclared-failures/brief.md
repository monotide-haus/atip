---
touches: []
waive:
  - rule: prose.code-citation
    section: outcome
    reason: "Error codes, API names and schema keywords are the contract terms a tool author writes."
  - rule: prose.code-citation
    section: flow
    reason: "Error codes, API names and schema keywords are the contract terms a tool author writes."
  - rule: prose.code-citation
    section: detail
    reason: "Error codes, API names and schema keywords are the contract terms a tool author writes."
  - rule: prose.code-citation
    section: acceptance
    reason: "Error codes, API names and schema keywords are the contract terms a tool author writes."
  - rule: prose.code-citation
    section: questions
    reason: "Error codes, API names and schema keywords are the contract terms a tool author writes."
  - rule: prose.length
    section: detail
    reason: "The request asks for every question of both behaviours to be settled here."
  - rule: prose.length
    section: brief
    reason: "The request asks for every question of both behaviours to be settled here."
---

# Answer an undeclared failure as a defect, and take a nested object argument from its schema

## Intent

`@monotide/atip` leaves two things to the tool author (monotide-haus/atip#205).

1. A handler can fail with a code its operation does not declare, through a cast from the general failure type. Nothing is logged. Another operation's code reaches the caller; a code in no registry becomes `INTERNAL` but keeps the failure's message and data.
2. A nested object argument is assembled by hand from an Effect Schema. A named schema then throws, a union two levels down is published although no domain may hold it, and a date member refuses every value.

## Desired outcome

==**An undeclared failure answers `INTERNAL` and is logged with its operation and code, and `jsonArgument(schema)` alone makes a nested object argument.**== The package is released as `@monotide/atip` 0.7.0, because a tool that relies on today's behaviour must change.

## User flow

==**F1 to F5 are about failures, F6 to F8 about the nested argument.**== F9 is the upgrade.

- **F1:** An author's code fails with a code → a caller sends the request → gets that code only if the operation lists or implies it.
- **F2:** A failure is undeclared → the caller reads `INTERNAL` → the author reads the operation and the code in the log.
- **F3:** A keyed write fails undeclared → the caller repeats the key → the work is reconciled, not blindly started again.
- **F4:** A batch, a stream or a monitor fails undeclared → the caller reads what had run → gets `INTERNAL` for the rest.
- **F5:** A tool's `authorize` or `authenticate` refuses → the caller sends the request → gets the same answer as before.
- **F6:** An author has an object schema → writes `jsonArgument(schema)` → the handler gets the decoded value.
- **F7:** An author's schema says more than a domain can → defines the tool → it throws, naming the member.
- **F8:** A caller sends a wrong nested value → reads the answer → `field` points at that member.
- **F9:** An author upgrades to 0.7.0 → reads the changelog → knows what to change.

## Step detail

### F1 Which codes an operation may answer

The rule judges the failure of five pieces of an operation's code: the handler, the `context` resolver, a destructive `plan` and `commit`, and a reconciler. It judges `code` alone, per operation:

| Allowed | Codes |
|---|---|
| what the operation's catalog lists in `errors` | its `errors`, validator codes, constraint codes and reconciliation code |
| always implied (ATIP-0022 5.2) | `INPUT_INVALID`, `INPUT_CONFLICT`, `INPUT_TOO_LARGE`, `OPERATION_NOT_FOUND`, `OPERATION_REQUIRED`, `AUTHENTICATION_REQUIRED`, `INTERNAL` |
| implied by a feature of this operation | `PLAN_STALE` (`commit` or `planDigest`), `CURSOR_INVALID` (`cursor`), `IDEMPOTENCY_KEY_CONFLICT` (`idempotencyKey`), `BATCH_INCOMPLETE` (a batch) |

Every other code is undeclared, core codes included. Examples are `UNVERIFIABLE`, `PLAN_STALE` without `commit`, and a code only another operation or `defineTool({ errors })` lists. To answer one, the operation lists it in `errors`. The core's own refusals are not judged.

Source: packages/atip/src/core.ts:245-246 and 776-788, packages/atip/src/catalog.ts:261-280 and 474-484, ATIP-0022 5.2

### F2 The answer and the log

The answer is that of a handler that throws: `INTERNAL`, `an unexpected defect`, `refused: false` (HTTP `500`, CLI exit `1`, MCP `isError`). ==**Nothing of the failure reaches the caller**==: no code, message, reason, field, hint, `details`, `data`, warnings, next step, work or `retryAfter`. `meta.context` stays.

The defect hook receives one `UndeclaredFailure`, a new export of `@monotide/atip`. It is an `Error` with:

- `operation`: the operation id;
- `code`: the undeclared code;
- `cause`: the failure as the code returned it;
- `message`: `<operation> failed with <code>, which the operation does not declare`.

The hooks keep their signatures: `defect` of `handle` and `handleBatch`, and `observe` of `fetchHandler`, whose event carries the value as `error`, `code` `INTERNAL` and status `500` (`200` on a stream).

`runCli` and `mcpHandler` take no hook, and today drop every defect. With no hook, the package writes the message as one line to stderr. This holds for the CLI, MCP, HTTP without `observe` and `handle` without `defect`. The line holds the operation id and the code, never the failure's message or cause. With a hook, the package writes nothing.

Source: packages/atip/src/core.ts:757-788, packages/atip/src/http.ts:57-68 and 887-895, packages/atip/src/cli.ts:560-564, packages/atip/src/mcp.ts:201 and 424-428

### F3 Idempotency keys

| Code that fails undeclared | Answer | Key |
|---|---|---|
| handler or `commit` | `INTERNAL` | `unknown`, as after a throw, whatever the code's condition says |
| `plan` | `INTERNAL` | released: a plan makes no effect |
| `context` resolver | `INTERNAL` | none reserved yet |
| reconciler | the operation's `REQUIRED` code, as when a reconciler throws | stays `unknown` |

A handler may have returned the failure before any effect, but the package cannot know it. An undeclared code's `refused` was never judged for this operation, and such a failure usually comes from a lower layer, maybe after a partial write:

- releasing the key could run the effect twice;
- settling it would answer `INTERNAL` to that key for good;
- `unknown` makes the next repeat ask the system that holds the effect: `not-started` runs the work, and a `replay-safe` operation without a reconciliation runs it again.

A reconciliation with no `reconcile` keeps refusing that key, as after a throw today.

The reconciler answers no `INTERNAL`, because ATIP-0043 1 step 5 requires the `REQUIRED` refusal while the outcome is unknown. The hook still receives the `UndeclaredFailure`. Today the repeat settles the key with whatever code the reconciler failed with, if that code did not refuse.

Source: packages/atip/src/core.ts:1016-1087 and 1198-1249, ATIP-0043 1

### F4 Batches, streams and monitors

- **Batch:** the item fails with `INTERNAL`, and `BATCH_INCOMPLETE` names `INTERNAL` in its message. Written items stay, the rest are skipped, and the hook is told once.
- **Stream:** events already sent stay, and the `end` line's result is `INTERNAL`. Before the first event, a declared refusal is one envelope as today; an undeclared one is a stream of `start` and `end` (HTTP `200`), as for a throw.
- **Monitor:** an undeclared code loses `meta.work`, so an MCP `tasks/get` answers an internal error. A monitor therefore lists every code its work can end with, and its code for an unknown id.

Source: packages/atip/src/core.ts:1571-1588 and 1682-1731, packages/atip/src/mcp.ts:215-255

### F5 authorize and authenticate

Both are out, and behave as today.

- `authorize` refuses with any code in the tool's registry; a code in no registry is `INTERNAL`. It is one policy of the whole tool, asked before the operation's code. Under F1, one forgotten declaration would turn a `403` into a `500`. With `authorizeDiscovery` it also answers for the discovery builtins, to which a tool cannot add a code.
- `authenticate` runs before an operation is known, and answers only `AUTHENTICATION_REQUIRED` or a registered `UNAVAILABLE` code.

The cost: a catalog can omit a code `authorize` answers. The README keeps asking authors to list it in each operation's `errors`.

Source: packages/atip/src/core.ts:828-861, packages/atip/src/http.ts:571-589

### F6 One call for a nested object

`jsonArgument` of `@monotide/atip/effect`, and of `@monotide/atip/zod`, also takes a schema of its library:

```ts
spec: jsonArgument(Spec).annotate({ description: "What to deploy" })
```

zod writes `.meta({ description })`. `jsonArgument(domain?)` with a hand-written JSON Schema stays and yields plain JSON. There is no second export.

- **Published:** the wire form of the schema, as the argument's `domain`, with `valueType` `json`.
- **Handler:** gets the schema's decoded type.
- **Decoding:** reads the same wire form that was published. A `Schema.Date` or `Schema.BigInt` member is sent as its JSON string. zod has no such form, so F7 refuses `z.date()`.
- **References:** a schema with an `identifier`, a `Schema.Class` or a zod `meta({ id })` yields `$defs`. Each reference is replaced by its definition, because a domain holds no `$ref` (ATIP-0020 2). A reused definition is copied.
- **Annotations:** `title`, `description`, `$comment` and `format` stay. Others that restrict nothing (`examples`, `default`, `x-` keys) are dropped. A member of such a name stays.
- **Extra members:** each library publishes what its schema says. An Effect struct and `z.strictObject` refuse them; `z.object` drops them.

The optional form is `Schema.optionalKey(jsonArgument(Spec))`, or zod's `.optional()`.

Source: packages/atip/src/effect.ts:214-224, packages/atip/src/zod.ts:92-103, ATIP-0020

### F7 What the declaration refuses

`defineTool` throws, naming the operation, the argument, the member and the reason:

| Schema, at any depth | Reason, and what to do |
|---|---|
| a union: `Schema.NullOr`, `Schema.optional`, `Schema.Number`, a tagged union | `anyOf` or `oneOf` is outside the domain profile; use `optionalKey` or `Finite` where they fit, else hand-write a domain |
| a tuple, `Schema.NonEmptyArray`, a bound on a list's length | `prefixItems`, `minItems` or `maxItems` is outside the profile; make the bound a validator |
| a recursive schema | its reference cannot be replaced; hand-write a domain |
| a check the JSON Schema leaves out: an Effect filter without one, a zod `.refine()` | a domain states every check; make it a validator |
| a member with no JSON form, such as `z.date()` or `z.bigint()` | the domain cannot say what to send |

The domain profile is now checked at every depth, for hand-written domains too. Today a `$ref` or `anyOf` below the first level of `properties` is published, and only the decoder, if any, enforces it. ATIP-0020 2 applies the profile at every level.

Source: packages/atip/src/domain.ts:178-231, packages/atip/src/effect.ts:72-99, packages/atip/src/zod.ts:27-59, packages/atip/src/schemas.ts:201-253

### F8 Refusals of a nested value

Both are refusals before any of the operation's code, `INPUT_INVALID`, with no piece of the value in the message.

- **Breaks the domain:** reason `INVALID_VALUE` or `MISSING_ARGUMENT`, `field` at the deepest member, such as `/spec/members/0/name`.
- **Passes the domain, fails the decoder** (a transformation that fails, such as a date string that is no date): reason `INVALID_VALUE`, `field` at the same member.

A validator can name a nested `field` of its own.

Source: packages/atip/src/core.ts:642-687

### F9 Release 0.7.0

| Today | In 0.7.0 | Fix |
|---|---|---|
| a code of another operation or of `defineTool({ errors })` is answered | `INTERNAL` | list the error in the operation's `errors` |
| a core code the operation neither implies nor lists is answered | `INTERNAL` | list it, such as `CoreErrors.UNVERIFIABLE` |
| a code in no registry is `INTERNAL` with its message and data | `INTERNAL` without them | define and list it |
| a domain keyword outside the profile, deep down, is accepted | `defineTool` throws | remove it or make it a validator |

The changelog has one line for each row, with its fix. Handler types still admit every core code, so a missing declaration shows at run time, in the log.

| File | Change |
|---|---|
| `packages/atip/package.json` | version 0.7.0 |
| `CHANGELOG.md` | `## TypeScript 0.7.0 (<date>)` |
| `packages/atip/README.md`, `approaches/typescript.md` | F1, F2 and `jsonArgument(schema)`; the version |
| `packages/atip/test/export-surface.json` | adds `UndeclaredFailure` |
| `spec/status.json`, `spec/STATUS.md` | regenerated |

No handler in the package's tests fails with an undeclared code; the only codes outside an operation document are `authorize` refusals of `schema` and `skills.list` (F5).

Source: monotide-haus/atip#205, packages/atip/src/operation.ts:497-500

## Acceptance

==**Each step has a passing case and a failing case, run by the package's tests.**==

| Step | Passes | Failure case |
|---|---|---|
| F1 | declared, validator and `CURSOR_INVALID` (with `cursor`) codes are answered | another operation's code, unlisted `UNVERIFIABLE` and an unregistered code answer `INTERNAL`, from handler, `context`, `plan` and `commit` |
| F2 | `defect` and `observe` receive operation, code and cause; stderr stays empty | with no hook (CLI, MCP, HTTP), one stderr line names both; no answer or line holds the failure's message or data |
| F3 | a declared refusal releases a key; a declared `FAILED` settles it | an undeclared refusal leaves the key `unknown` and the repeat reconciles; an undeclared reconciler failure answers `REQUIRED` |
| F4 | a batch item reports its declared code | an undeclared one reports `INTERNAL` and skips the rest; a stream with events ends in `INTERNAL` |
| F5 | `authorize` refuses with a registered, unlisted code, on `schema` too | a code in no registry is `INTERNAL` |
| F6 | on both libraries a named nested struct publishes no `$ref` and decodes; an Effect date member arrives as a `Date` | a handler typed for another shape fails the typecheck |
| F7 | optional members, literals, an open map and a member named `examples` define | each F7 row two levels down, and a hand-written deep `anyOf`, throw and name the member |
| F8 | a conforming document reaches the handler | a wrong type, a missing member and a bad date string point `field` at the member |
| F9 | tests, typecheck, lint, format and `bun scripts/status.ts --check` pass at 0.7.0 | a bumped version without regenerated status files fails `--check` |

## Questions and assumptions

- **Assumption:** `authorize` and `authenticate` stay out (F5).
- **Assumption:** an undeclared reconciler failure answers `REQUIRED`, not `INTERNAL`, as ATIP-0043 requires (F3).
- **Assumption:** `INPUT_CONFLICT` is allowed on every binding, although ATIP-0022 5.2 names it for the CLI: one operation behaves alike everywhere.
- **Assumption:** a finer input code (ATIP-0002 4.2) is listed like any code, as a declaration cannot mark one.
- **Assumption:** codes inside `details` are not judged: they are parts of one failure.
- **Assumption:** the stderr line also appears in CLI JSON mode. ATIP-0010 2.2 says stderr SHOULD hold only progress; a silent defect is worse.
- **Assumption:** handler types are not narrowed to implied core codes, which would take types computed from each input.
- **Assumption:** an answer settled before the upgrade is replayed as stored, as replay returns the first answer.
- **Assumption:** zod gets the same call, so both libraries publish one catalog for one shape.
- **Assumption:** no canon scenario is added, as the status collector refuses them (#204). The package tests carry the acceptance.

## Out of scope

- The Rust crate and `atip-check`.
- Logging thrown defects on the CLI and MCP, which stay silent as today.
- Unions and list length bounds in a domain: that changes ATIP-0020 2.
- Stopping an author who pairs a hand-written domain with a decoder of their own.
- Specification text: no clause changes.
