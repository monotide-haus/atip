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
    reason: "The request asks for every question of the three behaviours to be settled here."
  - rule: prose.length
    section: acceptance
    reason: "The plan review asked for a case for each key state, stream, monitor and hook the steps state."
  - rule: prose.length
    section: questions
    reason: "Each assumption is a choice the request left open, stated once."
  - rule: prose.length
    section: brief
    reason: "The request asks for every question of the three behaviours to be settled here."
---

# Answer an undeclared failure as a defect, take a nested object argument from its schema, and bind a key to the document sent

Source: spec/ATIP-0022-catalog.md#5-operation, spec/ATIP-0020-argument-domains.md#2-keywords, spec/ATIP-0043-idempotency-keys.md#1-idempotency-keys-idempotencykey; issues monotide-haus/atip#205 and monotide-haus/atip#211.

## Intent

`@monotide/atip` leaves two things to the tool author (monotide-haus/atip#205), and a defect blocks the second (#211).

1. A handler can fail with a code its operation does not declare, through a cast. Nothing is logged. Another operation's code reaches the caller; a code in no registry becomes `INTERNAL` but keeps the failure's message and data.
2. A nested object argument is assembled by hand from an Effect Schema. A named schema then throws, a deep union is published although no domain may hold it, and a date member refuses every value.
3. An idempotency key is bound to the decoded arguments, where two dates look alike. A second write with another date gets the first answer and never runs.

## Desired outcome

==**An undeclared failure answers `INTERNAL` and is logged with its operation and code, and `jsonArgument(schema)` alone makes a nested object argument.**== An idempotency key is bound to the document the caller sent. The package is released as `@monotide/atip` 0.7.0, because a tool that relies on today's behaviour must change.

## User flow

==**F1 to F5 are about failures, F6 to F8 about the nested argument.**== F9 is the upgrade, F10 the idempotency key.

- **F1:** An author's code fails with a code → a caller sends the request → gets that code only if the operation lists or implies it.
- **F2:** A failure is undeclared → the caller reads `INTERNAL` → the author reads the operation and the code in the log.
- **F3:** A keyed write fails undeclared → the caller repeats the key → the work is reconciled, not blindly started again.
- **F4:** A batch, a stream or a monitor fails undeclared → the caller reads what had run → gets `INTERNAL` for the rest.
- **F5:** A tool's `authorize` or `authenticate` refuses → the caller sends the request → gets the same answer as before.
- **F6:** An author has an object schema → writes `jsonArgument(schema)` → the handler gets the decoded value.
- **F7:** An author's schema says more than a domain can → defines the tool → it throws, naming the member.
- **F8:** A caller sends a wrong nested value → reads the answer → `field` points at that member.
- **F9:** An author upgrades to 0.7.0 → reads the changelog → knows what to change.
- **F10:** A caller repeats a key with another date → sends the request → gets `IDEMPOTENCY_KEY_CONFLICT`, not the first answer.

## Step detail

### F1 Which codes an operation may answer

The rule judges the failure of five pieces of an operation's code: the handler, the `context` resolver, a destructive `plan` and `commit`, and a reconciler. It judges `code` alone, per operation:

| Allowed | Codes |
|---|---|
| what the operation's catalog lists in `errors` | its `errors`, validator codes, constraint codes and reconciliation code |
| always implied (ATIP-0022 5.2) | `INPUT_INVALID`, `INPUT_CONFLICT`, `INPUT_TOO_LARGE`, `OPERATION_NOT_FOUND`, `OPERATION_REQUIRED`, `AUTHENTICATION_REQUIRED`, `INTERNAL` |
| implied by a feature of this operation | `PLAN_STALE` (`commit` or `planDigest`), `CURSOR_INVALID` (`cursor`), `IDEMPOTENCY_KEY_CONFLICT` (`idempotencyKey`), `BATCH_INCOMPLETE` (a batch) |

Every other code is undeclared, core codes included. Examples are `UNVERIFIABLE`, `PLAN_STALE` without `commit`, and a code only another operation or `defineTool({ errors })` lists. To answer one, the operation lists it in `errors`. The core's own refusals are not judged.

- **One set on every binding:** it is read from the CLI catalog. The HTTP and MCP catalogs drop `input.batch`, and would refuse `BATCH_INCOMPLETE` there alone.
- **A returned `INTERNAL`** keeps its code, which is implied, and nothing else. It is answered, logged and keyed as an undeclared failure (F2, F3), also when the operation lists it. Its text is usually that of an error the code caught, and a caller can do nothing with it.

Source: packages/atip/src/core.ts:245-246 and 776-788, packages/atip/src/catalog.ts:261-280, 556-572 and 842-856, ATIP-0022 5.2

### F2 The answer and the log

The answer is that of a handler that throws: `INTERNAL`, `an unexpected defect`, `refused: false` (HTTP `500`, CLI exit `1`, MCP `isError`). ==**Nothing of the failure reaches the caller**==: no code, message, reason, field, hint, `details`, `data`, warnings, next step, work or `retryAfter`. `meta.context` stays.

The defect hook receives one `UndeclaredFailure`, a new export of `@monotide/atip`. It is an `Error` with:

- `operation`: the operation id;
- `code`: the undeclared code, or `(malformed code)` for a value that is neither a core code nor within the grammar and the 63 characters of ATIP-0002 2.1;
- `cause`: the failure as the code returned it, raw code included;
- `requestId`: the request's `x-request-id`, when the host gives one; the package never makes one;
- `message`: `<operation> failed with <code>, which the operation does not declare`, or `<operation> returned INTERNAL`; then ` (request <id>)` when there is an id.

A cast can carry any string as a code, such as text of an upstream answer. The placeholder keeps it from breaking or forging a log line, or carrying a secret into it.

`requestId` is the `x-request-id` member of what `requestMeta` of `fetchHandler` returned for the request. Only 1 to 128 letters, digits, `.`, `_`, `:` and `-` are taken, for the same reason. The CLI, MCP and `handle` have no such member, so it is absent there.

The hooks keep their signatures: `defect` of `handle` and `handleBatch`, and `observe` of `fetchHandler`. Its event carries the value as `error`. Its `code` and `status` are those of the answer: `INTERNAL` with `500`, or with `200` on a stream. After a reconciler they are the `REQUIRED` code and its status (F3).

Each undeclared failure is logged once:

| Who takes it | Log |
|---|---|
| a hook that is called with it and returns | the hook alone; the package writes nothing |
| no hook: `runCli`, `mcpHandler`, `fetchHandler` without `observe`, `handle` or `handleBatch` without `defect` | `message` as one line on stderr |
| a hook that did not receive it: `observe` already ran, because the client cancelled the stream while the handler went on; or the hook threw | the same line |

The line never holds the failure's own message or `cause`. The CLI writes it through the `stderr` of its `CliIo`, every other path through `console.error`, as the report of an `observe` that throws is written today. That report stays, beside the line.

The documentation of both hooks warns that `cause` is the raw error: written as it is to a log or a trace, it can carry a person's text or a secret. A log takes `operation`, `code` and `requestId`.

Source: packages/atip/src/core.ts:757-788, packages/atip/src/http.ts:57-68, 284-301, 467-515 and 887-895, packages/atip/src/cli.ts:17 and 560-564, packages/atip/src/mcp.ts:201 and 424-428, packages/atip/src/codes.ts:33, ATIP-0002 2.1

### F3 Idempotency keys

| Code that fails undeclared | Answer | Key |
|---|---|---|
| handler or `commit`, a returned `INTERNAL` included | `INTERNAL` | `unknown`, as after a throw, whatever the code's condition says |
| `plan` | `INTERNAL` | released: a plan makes no effect |
| `context` resolver | `INTERNAL` | none reserved yet |
| reconciler, a returned `INTERNAL` included | the operation's `REQUIRED` code, as when a reconciler throws | stays `unknown` |
| handler of a CLI batch item | `INTERNAL` in the batch report (F4) | none: a batch reserves no key today, so a repeat runs the item again (#212, out of scope) |

A handler may have returned the failure before any effect, but the package cannot know it. An undeclared code's `refused` was never judged for this operation, and such a failure usually comes from a lower layer, maybe after a partial write:

- releasing the key could run the effect twice;
- settling it would answer `INTERNAL` to that key for good;
- `unknown` makes the next repeat ask the system that holds the effect: `not-started` runs the work, and a `replay-safe` operation without a reconciliation runs it again.

A reconciliation with no `reconcile` keeps refusing that key, as after a throw today.

ATIP-0043 1 step 5 requires the `REQUIRED` refusal while the outcome is unknown, and `INTERNAL` says nothing about the outcome. So a reconciler's `INTERNAL` is treated as undeclared: the hook or stderr gets the `UndeclaredFailure`, the caller gets none of its text. Today the repeat settles the key with whatever code the reconciler failed with, `INTERNAL` too, if that code did not refuse. A declared code of a reconciler works as today.

Source: packages/atip/src/core.ts:1016-1087 and 1198-1249, ATIP-0043 1

### F4 Batches, streams and monitors

- **Batch:** the item fails with `INTERNAL`, and `BATCH_INCOMPLETE` names `INTERNAL` in its message. Written items stay, the rest are skipped, and the failure is logged once. The items hold no idempotency key (F3).
- **Stream:** events already sent stay, and the `end` line's result is `INTERNAL`. Before the first event, a declared refusal is one envelope as today; an undeclared one is a stream of `start` and `end` (HTTP `200`), as for a throw. After the client cancelled, nobody reads the answer, and the failure is still logged (F2).
- **Monitor:** an undeclared code loses `meta.work`, so an MCP `tasks/get` answers an internal error. A monitor therefore lists every code its work can end with, and its code for an unknown id.

Source: packages/atip/src/core.ts:1571-1588 and 1682-1731, packages/atip/src/http.ts:467-515, packages/atip/src/mcp.ts:215-255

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
- **Decoding:** reads the same wire form that was published.
- **References:** a schema with an `identifier`, a `Schema.Class` or a zod `meta({ id })` yields `$defs`. Each reference is replaced by its definition, because a domain holds no `$ref` (ATIP-0020 2). A reused definition is copied.
- **Annotations:** `title`, `description`, `$comment` and `format` stay. Others that restrict nothing (`examples`, `default`, `x-` keys) are dropped. A member of such a name stays.
- **Open maps:** zod publishes `z.record(z.string(), X)` with `propertyNames` `{"type": "string"}`, which restricts nothing: it is dropped, so the map defines. Effect publishes none.
- **Extra members:** each library publishes what its schema says. An Effect struct and `z.strictObject` refuse them; `z.object` drops them.
- **Patterns:** two spellings are rewritten to the profile's own, with the same meaning: `\d` to `[0-9]`, and a group `(?:` to `(`. Nothing else in a pattern changes.
- **Pattern flags:** JSON Schema has none, so a pattern with `i`, `m` or `s` is refused, never published without the flag (F7). `s` changes only `.`, which the profile refuses anyway; it goes with the others, as Effect treats it today. `d`, `g`, `y` and `u` are harmless on both libraries, `v` on zod: the match stays the same. An Effect pattern still needs `u`.

The pattern rule covers every argument schema of a library, a plain argument too. Without it, no zod date string and no Effect `BigInt` defines. A hand-written domain is not rewritten. With effect 4.2.1 and zod 4.6.7:

| Member | Published | Result |
|---|---|---|
| Effect `Schema.Date`, `Schema.URL` | a string without a pattern | defines; the handler gets a `Date`, a `URL` |
| Effect `Schema.BigInt` | `^-?\d+$` | defines once rewritten; the handler gets a `bigint` |
| zod `z.iso.date()`, `z.iso.datetime()`, `z.iso.time()`, `z.email()` | a pattern with `\d` or `(?:` | defines once rewritten; the handler gets the string |
| zod `z.url()` | `format` `uri`, no pattern | defines; the handler gets the string |

For a `Date` on zod, the author converts the string: `z.iso.date().transform((text) => new Date(text))`, or a `z.codec` from it to `z.date()`. `z.date()` alone has no wire form (F7).

The optional form is `Schema.optionalKey(jsonArgument(Spec))`, or zod's `.optional()`.

Source: packages/atip/src/effect.ts:214-224, packages/atip/src/zod.ts:92-103, ATIP-0020

### F7 What the declaration refuses

`defineTool` throws, naming the operation, the argument, the member and the reason:

| Schema, at any depth | Reason, and what to do |
|---|---|
| a union published as `anyOf` or `oneOf`: `Schema.NullOr`, `Schema.optional`, `Schema.Number`, a tagged union, a nullable zod object | outside the domain profile; use `optionalKey` or `Finite` where they fit, else hand-write a domain. zod's `z.string().nullable()` is a list of types and defines |
| a tuple, `Schema.NonEmptyArray`, Effect's `ReadonlyMap`, a check on a whole list | `prefixItems`, `minItems`, `maxItems` or `uniqueItems` is outside the profile; make it a validator |
| a map whose keys are checked: `z.record` with an enum, a pattern or a length as key, an Effect record with a pattern as key | `propertyNames` or `patternProperties` is outside the profile; write an object with those members, or make it a validator |
| a pattern outside the profile after the rewriting of F6: `startsWith`, `z.hostname()`, `z.iso.duration()`, any lookahead | ATIP-0020 3; write a whole `^…$` pattern in the profile, or make it a validator |
| a pattern with the flag `i`, `m` or `s`, on both libraries | a domain cannot state the flag; write both cases, as in `[Aa]`, and drop it |
| two patterns on one string | `allOf` is outside the profile; write one pattern |
| bytes: `Schema.Uint8Array`, `z.base64()`, `z.file()` | `contentEncoding` is outside the profile; take a string |
| a recursive schema, zod's `z.json()` included | its reference cannot be replaced; hand-write a domain, or use `z.unknown()` for any JSON |
| a check the JSON Schema leaves out, on a member or on a map's key: an Effect filter without one, an Effect pattern without the `u` flag, a zod `.refine()`, `jsonArgument(domain)` used as a member | a domain states every check; add the flag, write the member as a schema, or make it a validator |
| a member with no JSON form on the wire side: zod's `z.date()`, `z.coerce.date()`, `z.bigint()`, `z.map()`, `z.set()`, `z.custom()`, Effect's `Schema.instanceOf` | the domain cannot say what to send; convert from a string or a list (F6) |

Any other keyword outside the profile throws the same way, by its name. The last two rows are read from the schema itself. zod publishes `z.date()` as `{}`, exactly as `z.unknown()`, which may hold any JSON and defines.

The domain profile is now checked at every depth, for hand-written domains too. Today a `$ref` or `anyOf` below the first level of `properties` is published, and only the decoder, if any, enforces it. ATIP-0020 2 applies the profile at every level.

Source: packages/atip/src/domain.ts:178-231, packages/atip/src/effect.ts:72-99, packages/atip/src/zod.ts:27-59, packages/atip/src/schemas.ts:201-253

### F8 Refusals of a nested value

Both are refusals before any of the operation's code, `INPUT_INVALID`, with no piece of the value in the message.

- **Breaks the domain:** reason `INVALID_VALUE` or `MISSING_ARGUMENT`, `field` at the deepest member, such as `/spec/members/0/name`. A zod `z.iso.date()` member refuses `2026-02-30` here, by its pattern.
- **Passes the domain, fails the decoder:** reason `INVALID_VALUE`, `field` at the same member. An Effect `Schema.Date` member refuses `abc` here, because its domain says only that it is a string. So does `z.url()`.

A validator can name a nested `field` of its own.

Source: packages/atip/src/core.ts:642-687

### F9 Release 0.7.0

| Today | In 0.7.0 | Fix |
|---|---|---|
| a code of another operation or of `defineTool({ errors })` is answered | `INTERNAL` | list the error in the operation's `errors` |
| a core code the operation neither implies nor lists is answered | `INTERNAL` | list it, such as `CoreErrors.UNVERIFIABLE` |
| a code in no registry is `INTERNAL` with its message and data | `INTERNAL` without them | define and list it |
| an `INTERNAL` a handler returns keeps its message and data, and settles the key | the fixed message, no data, and the key stays `unknown` | declare a code of your own for what a caller can act on |
| a reconciler's `INTERNAL` settles the key | the `REQUIRED` refusal; the key stays `unknown` | answer `unknown`, or a declared code |
| a domain keyword outside the profile, deep down, is accepted | `defineTool` throws | remove it or make it a validator |
| a zod pattern with the flag `i`, `m` or `s` is published without it, on a plain argument too | `defineTool` throws, naming the flag | write both cases, as in `[Aa]`, and drop the flag |
| a key is bound to the decoded arguments (#211) | it is bound to the document sent (F10) | before the upgrade, let the keyed requests F10 names end; after it, look for the first effect before using a new key |
| under one key, leaving an argument out and giving `false`, a count of `0` or `[]` conflict | they are one request, and the repeat replays (F10) | a handler that tells them apart takes an enum or an argument of its own |

The changelog has one line for each row, with its fix. The lines of the first two rows also say what else moves with the answer:

- a key that a refusal released stays `unknown`, for good when the reconciliation has no `reconcile`;
- a reconciler's failure answers `REQUIRED` and no longer settles the key;
- the HTTP status becomes `500` and the CLI exit `1`, and a stream operation that refused before its first event now starts a stream that ends in `INTERNAL`;
- without a hook, a line appears on stderr.

One more line names what is new: `jsonArgument(schema)`, `UndeclaredFailure`, and the patterns that now define (F6).

Handler types still admit every core code, so a missing declaration shows at run time, in the log.

| File | Change |
|---|---|
| `packages/atip/package.json` | version 0.7.0 |
| `CHANGELOG.md` | `## TypeScript 0.7.0 (<date>)`, which takes in the TypeScript entries under `Unreleased` |
| `packages/atip/README.md`, `approaches/typescript.md` | F1, F2, `jsonArgument(schema)` and what a key is bound to (F10); the version |
| `packages/atip/test/export-surface.json` | adds `UndeclaredFailure` |
| `spec/status.json`, `spec/STATUS.md` | regenerated |

No handler in the package's tests fails with an undeclared code; the only codes outside an operation document are `authorize` refusals of `schema` and `skills.list` (F5).

Source: monotide-haus/atip#205, monotide-haus/atip#211, packages/atip/src/operation.ts:497-500

### F10 What a key is bound to

A key is bound to the input document as sent, with defaults filled and `idempotencyKey` left out (ATIP-0043 1 step 1), never to decoded values. Today a decoded `Date`, `Set` or `Map` is written as `{}`, so another date replays the first answer. A decoded `bigint` makes the request fail before a key is reserved. The Rust crate already binds the document.

Every binding hands the core this document as JSON values before anything is decoded:

| Binding | The document |
|---|---|
| CLI | the flags, operands and declared environment variables, each turned from text into its argument's JSON type, merged with `--input` |
| HTTP | the path, the control arguments of the query string in their JSON type, and the body |
| MCP | `arguments` as given |

The fingerprint is then built in four steps, the same for zod and Effect:

1. An absent argument gets the default of its schema, if sending that default gives the handler the same value. The `false` of a boolean and the `0` of a count are filled too, although the catalog omits them.
2. `idempotencyKey` is left out.
3. The rest is written as JSON with the members in name order, as today.
4. If the handler gets exactly this document, the text stands, and is the one 0.6.0 stored. Otherwise the document is written as the one element of a list.

Step 1 leaves a transformed default out. With `z.string().default("a").transform((s) => s + "!")` the handler gets `a!` for `{}` but `a!!` for `{"x": "a!"}`. Filling `a!` would make them one request.

Step 4 keeps the same mix-up out of an upgrade: 0.6.0 stored decoded values, never as a list.

Two requests are one payload when their texts are equal. They are also one when one leaves out an argument without a schema default and the other gives it empty: `false`, a count of `0`, or `[]`. ATIP-0019 1.1 gives both the same meaning, so the normalised document of ATIP-0043 1 step 1 is the same, and step 3 replays the answer.

- The core compares the stored text with the new one, so a key 0.6.0 stored matches in either spelling. The texts themselves stay as sent.
- This is the only replay across two handler values, an absent argument and an empty one. A handler that tells them apart, such as an update where `[]` clears a list, departs from ATIP-0019 1.1. The README says so.
- It holds only where the empty value decodes to itself. A list that becomes a `Set` conflicts, and so does an empty `fields`, which no input schema decodes.
- Which argument is a count is read from the CLI catalog, because the other catalogs drop `cli`.
- A default inside a nested value is not filled: leaving it out and writing it are two documents.
- `fields` belongs to the document. Today it is lost, and a repeat with other `fields` gets the first selection.
- The `inputDocument` shape of the published wire schemas describes examples and steps. It plays no part here.

What becomes of a key 0.6.0 stored, when 0.7.0 gets its repeat:

| The first request | Repeat with the same arguments |
|---|---|
| every argument decodes to itself, and no `fields` | the fingerprint is the same byte for byte: replayed, awaited or reconciled as before |
| an argument decodes to another value (a date, a number from a string, a string that is trimmed), a transformed default was used, or `fields` was given | `IDEMPOTENCY_KEY_CONFLICT`, `refused: true`; nothing runs, whatever state the key is in |
| a `bigint` argument | no key was stored: the request had failed |

The second row is a safe refusal, but its hint says to use a new key, which would start the work again. The changelog therefore tells the author what to do first (F9). The old fingerprint is not accepted beside the new one: for a date it matches every other date, which is the defect itself. `memoryIdempotencyStore` keeps no key over a restart, so only a tool with a store of its own meets this.

Source: monotide-haus/atip#211, packages/atip/src/core.ts:393-397 and 1139-1165, packages/atip/src/json.ts, packages/atip/src/schemas.ts:187-285, packages/atip/src/cli.ts:88 and 548-564, packages/atip/src/http.ts:886, crates/atip/src/idempotency.rs, ATIP-0043 1

## Acceptance

==**Each step has a passing case and a failing case, run by the package's tests.**==

| Step | Passes | Failure case |
|---|---|---|
| F1 | declared, validator and `CURSOR_INVALID` (with `cursor`) codes are answered; `BATCH_INCOMPLETE` of a batch operation is answered on HTTP as on the CLI | another operation's code, unlisted `UNVERIFIABLE` and an unregistered code answer `INTERNAL`, from handler, `context`, `plan` and `commit` |
| F2 | `defect` and `observe` receive operation, code and cause once; stderr stays empty | with no hook (`stderr` of `CliIo`, `console.error` for MCP and HTTP), one line names both |
| F2, returned `INTERNAL` | the answer has the fixed message, and the hook gets the `UndeclaredFailure` once | neither the answer nor the line holds the message or data the handler wrote; a keyed repeat does not get a stored `500` |
| F2, request id | with `x-request-id` from `requestMeta`, the hook's value and the line hold it | without one, or with one outside the grammar, `requestId` is absent and the line has no request part |
| F2, hook missed | a stream read to its end is observed with the failure, and stderr stays empty | the client cancels after the first event and the handler then fails undeclared: `observe` ran once without it, and stderr has one line; a hook that throws: one line for the failure |
| F2, content | a well-formed code is printed | a code with a line break is printed as `(malformed code)`, on one line; no answer or line holds the failure's message or data |
| F3 | a declared refusal releases a key; a declared `FAILED` settles it | after an undeclared refusal of the handler, and of `commit`, the key is `unknown` and the repeat reconciles; after one of `plan`, the key is released and the repeat runs |
| F3, reconciler | a declared code of a reconciler is answered as today | an undeclared code and a returned `INTERNAL` answer `REQUIRED`, the key stays `unknown`, and `observe` receives the `UndeclaredFailure` with the code and status of the `REQUIRED` answer |
| F4 | a batch item reports its declared code; a monitor's declared code keeps the task in `tasks/get` | an undeclared one reports `INTERNAL` and skips the rest; a monitor's undeclared code makes `tasks/get` answer `-32603` |
| F4, stream | a declared refusal before the first event is one envelope | an undeclared one before the first event is `start` and `end` with HTTP `200`; one after an event keeps the event and ends in `INTERNAL` |
| F5 | `authorize` refuses with a registered, unlisted code, on `schema` too | a code in no registry is `INTERNAL` |
| F6 | on both libraries a named nested struct publishes no `$ref` and decodes; Effect `Date` and `BigInt` members arrive decoded; zod `z.iso.date()`, `z.iso.datetime()` and `z.email()` members arrive as strings, and one converted to a `Date` as a `Date`; each published pattern is in the profile | a handler typed for another shape fails the typecheck; a hand-written domain with `\d` still throws |
| F7 | optional members, literals, an open map on both libraries, `z.unknown()`, a member named `examples`, and a zod pattern with `g` or `u` define | each F7 row two levels down, a hand-written deep `anyOf`, and `/^id-\d+$/i` as a plain zod argument throw and name the member |
| F8 | a conforming document reaches the handler | a wrong type, a missing member and a bad date string on each library (`abc` for `Schema.Date`, `2026-02-30` for `z.iso.date()`) point `field` at the member |
| F9 | tests, typecheck, lint, format and `bun scripts/status.ts --check` pass at 0.7.0 | a bumped version without regenerated status files fails `--check` |
| F10 | on both libraries, strings, numbers, lists, JSON, an absent argument with a plain default, `false` and `0` give the literal fingerprint 0.6.0 stored, the same on CLI, HTTP and MCP; a repeat with the same date replays | another date, set or `bigint`, and other `fields`, under the same key answer `IDEMPOTENCY_KEY_CONFLICT`, and the handler ran once |
| F10, transformed default | the same document replays | on both libraries, `{}` and the decoded default sent as a value conflict, in either order |
| F10, empty values | without a schema default, an omitted argument and `false`, a count of `0` or `[]` replay in either order, on every binding | `true`, `1` and `["x"]` conflict with the omitted argument; `[]` conflicts with a schema default `["z"]` |
| F10, upgrade | a key stored by 0.6.0 for plain arguments replays, also when the repeat spells an empty value the other way | one stored for a date argument, or for a transformed default, answers `IDEMPOTENCY_KEY_CONFLICT`, and the handler does not run |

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
- **Assumption:** library patterns are rewritten, not refused. Refusing them would make authors change the date strings of schemas they share with other code. The two rewritings are exact; a pattern that needs more is refused.
- **Assumption:** a zod pattern without the `u` flag is published as today, although callers read it with `u`. The two differ for `\p{…}` and for characters outside the basic plane. zod's own patterns carry no `u`, so its absence cannot be refused.
- **Assumption:** a decoder may refuse a string its domain admits (F8), as a plain `Schema.DateFromString` argument does today. The argument's description says which string it takes.
- **Assumption:** the document is bound as parsed. Two integers beyond 2^53 inside a JSON value that parse to one number are one document.
- **Assumption:** the fingerprint stays the JSON text and is not hashed as in the Rust crate, because a hash would turn away every stored key.
- **Assumption:** no canon scenario is added, as the status collector refuses them (#204). The package tests carry the acceptance.
- **Assumption:** the source lines are those of 0.6.0, commit 56576466.

## Out of scope

- The Rust crate and `atip-check`.
- Keys of CLI batch items, which are reserved by no store today (#212). F3's promise of reconciliation holds for single requests only.
- Logging thrown defects where no hook receives them: on the CLI, on MCP and after a cancelled stream they stay silent as today.
- Unions and list length bounds in a domain: that changes ATIP-0020 2.
- Stopping an author who pairs a hand-written domain with a decoder of their own.
- Specification text: no clause changes.
