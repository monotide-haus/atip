# Changelog

What each version of the contract, the Rust crates and the TypeScript package changed, newest first. Unreleased
versions are at the top.

## The minor 2.1 of the contract (open)

A tool that uses nothing below answers as before and declares `contractVersion` `"2.0"`; byte for byte, but for the
contract's schemas its `openapi.json` carries, which list the newest minor's OPTIONAL members (ATIP-0052 1.1). One that
declares `planMemory`, `tree.groups` or the `guides` of a collection, registers a `TIMEOUT` code, has its MCP server
give idempotency keys or bounds the length of a list declares `"2.1"` on every binding.

- **A wait that runs out is answered `503`, not `504` (D73).** A gateway or CDN can replace the body of a `504` with its
  own page, and the caller then reads no code and no next step. A tool that declares `2.0` keeps `504`.

- **A caller never copies a `planDigest` (issue #262).** A `destructive` operation may declare `planMemory`: the tool
  keeps the digest of the plan it last showed a party, and that party commits with `commit: true` alone (ATIP-0041 1.6).
  The party is named by the program that runs or embeds the tool, never by the request. The commit step of such a preview
  leaves `planDigest` out; a commit without a plan shown to its party is refused, and one of a plan that changed is
  `PLAN_STALE` at `/commit`.
- **A party that never copies a `planDigest` need not see one (issue #267).** An MCP server that knows the party of a
  connection may leave `planDigest` out of what that connection is shown of the operations that declare `planMemory`: its
  `schema` answers, a preview's `data` and a refusal (ATIP-0041 1.7). A digest sent all the same still counts.
- **A caller never invents an `idempotencyKey`.** An MCP server may give the key itself and take no argument for it
  (ATIP-0043 1 step 9). Its operation documents say nothing of the key: not in `constraints`, which it judges as it
  shows them, nor in an `IDEMPOTENCY_` code of `errors` other than the reconciliation's. A call that a constraint would
  refuse with a key runs without one.
- **An operation that needs a key says so (ATIP-0043 1 step 10).** It should declare `idempotencyKey` with
  `required: true`, and the tool may register `IDEMPOTENCY_KEY_REQUIRED` for a request without the key. Every operation of
  the tool that requires the key then lists the code. A tool that does so declares no other contract version for it.
- **A domain says how many entries a list takes (ATIP-0020 2).** A `json` domain may hold `minItems` and `maxItems`,
  at any depth. A list outside them is refused like any value outside its domain.
- **One short form of a long identifier (ATIP-0056, new):** eight hexadecimal digits that text shows, and that an
  argument may accept.
- **An item of `details` need not repeat the names of the arguments (ATIP-0002 1.1).** An item for a missing or an
  unknown argument that has no `expected` has the list of the error itself.
- **A batch may be refused by its state before the first write (ATIP-0047 2.2).** A tool may judge every item against
  the current state before any item executes, and answers an item refused then as a failed preflight, with nothing
  written. An operation whose writes cannot be undone may so refuse the whole batch instead of reporting items as written
  that it did not write.
- **Collections may be grouped and name their guides (D75).** `tree.groups` lists groups of collections, and a collection
  document may carry `guides`, ids that `skills.list` lists (ATIP-0022 3.1 and 4.1). A tool that declares either declares
  `2.1`. The answer of a tool with groups to `schema` without arguments may leave out the entries of the operations of
  collections on every binding, as it already may on MCP.
- **A deployment may omit what the caller cannot use (ATIP-0022 2.1).** It may leave out the operations of a feature that
  is off for the caller, as well as those the caller is not authorised for.
- **`--help` says more (ATIP-0035 1.4).** The help of an operation should tell required arguments from optional ones and
  show its first example as one command line; the root help of a tool that declares `groups` should list them.
- **The root `--help` is at most 10,000 characters (ATIP-0035 1.5, D76).** An agent reads it first and pays for it on
  every use. A tool that declares `2.1` must keep to the limit, counted in Unicode code points over the whole of stdout; a
  tool that declares `2.0` should. A tool with many collections declares `groups`, shows them and leaves the operations to
  the `--help` of a collection and to `schema`.
- **The verbs of a collection are closed (ATIP-0018 1.5 to 1.7, D77).** `search` is the sixth standard verb, 46 common
  verbs have one meaning each, and the verb of a collection's operation is one of them, `<common verb>-<noun>`, or a word
  the tool declares in `tree.verbs` with the nearest listed verb, its meaning and why. A collection that is no singleton
  has a plural name, or declares its `singular`. A tool that declares `2.1` must keep to these words; one that declares
  `2.0` should, and changes nothing. The shapes of `search` and of a transition are a SHOULD for both.
- **In `2.1`, `meta.page.nextCursor` carries the next page alone (ATIP-0028@3.0, D78).** A tool that declares `2.1`
  should not repeat the continuation cursor as a next-page step in `meta.next`; if it still includes a next-page step in
  `meta.next`, its cursor and arguments must still match `meta.page.nextCursor` and the request. A tool that declares
  `2.0` keeps the next-page step in `meta.next`.
- **Included `many: true` relations get `defaultLimit`, deterministic order, and `meta.included` (ATIP-0032@2.0, D79).**
  On `2.1`, a `many: true` relation in `query.relations` may declare `defaultLimit` (`1 <= defaultLimit <= maxLimit`),
  its target collection must offer `<target>.list`, embedded arrays follow the target's `query.defaultSort` plus `"id"`
  ascending with no per-relation `sort` or cursor, and every cut array is reported in `meta.included` as
  `{path, total?, next}` where `next` is a runnable `<target>.list` step without `cursor` or `limit`.

## TypeScript 0.31.0, crate atip 0.23.0 and atip-check 0.31.1 (2027-01-02)

- **A missing `idempotencyKey` may have the tool's own code (ATIP-0043 1 step 10).** Where an operation requires the key
  and lists the registered code `IDEMPOTENCY_KEY_REQUIRED` in its `errors`, `@monotide/atip` and the crate answer a
  request without the key with that code at `/idempotencyKey`: `400` on HTTP, exit `2` on the CLI. The answer was
  `INPUT_INVALID`, reason `MISSING_ARGUMENT` (`422`), so a tool with such a code had to declare the key optional. An
  operation that does not list the code answers as before.
- **Each item of `details` has its own code.** With several problems the first one still gives the refusal its code,
  reason and `field`. The reason of an item is now looked up under the code of that item (TypeScript).
- **The crate hints at a missing argument as the package does.** A refusal for one missing argument has the hint
  `give the <name>`. With several problems neither the refusal nor an item of `details` has a hint.
- **`atip check` accepts `IDEMPOTENCY_KEY_REQUIRED` for a missing key.** `L1.error-field` failed an answer with that code
  at the required `idempotencyKey` the request lacked. At any other argument the request lacks it still fails. The crate's
  `check` module has the same rule.

## TypeScript 0.30.1 (2027-01-02)

- **A request whose caller left while it sent its body is observed as `499`, not as a defect.** Where the host did not
  interrupt the request itself, the broken read was answered `INTERNAL` and `observe` was given the `AbortError` of the
  server as `error`. The handler now ends such a request as an interruption with Effect's `ClientAbort`, as
  `toWebHandler` does. A body that breaks off while its caller is still there stays a defect.

## TypeScript 0.30.0, crate atip 0.22.0 and atip-check 0.31.0 (2027-01-01)

- **Included `many: true` relations (`defaultLimit`, deterministic order, `meta.included`) on `2.1` (ATIP-0032@2.0, D79).**
  - `@monotide/atip` adds optional `defaultLimit` on `many: true` relations (promoting `contractVersion` to `"2.1"` and
    emitting `default` on `Include.<relation>.limit`), enforces `<target>.list` on `2.1`, exports `Included`, and lets
    handlers pass `{ included }` to `answer(...)` on `2.1` while refusing it on `2.0`.
  - `atip` adds `Relation.default_limit`, `Included`, and `Meta.included`, promotes `Catalog::contract_version()` to
    `"2.1"` on `defaultLimit`, validates `cat.query-relation-default-limit`, `cat.query-relation-target-list`, and all
    eight `included.*` envelope rules (`included.on-2-0`, `included.path-duplicate`, `included.path-invalid`,
    `included.order`, `included.total`, `included.limit`, `included.next-operation`, `included.next-arguments`).
  - `atip-check` adds `L1.included` (advisory on `2.0`, required on `2.1`) probing cut `many: true` relations, verifying
    `meta.included` emission and following each `meta.included[].next` step in a fresh process, and inspects
    `meta.included[].next` in `L0.step-secrets`.

## TypeScript 0.29.0, crate atip 0.21.0 and atip-check 0.30.0 (2027-01-01)

- **`meta.page.nextCursor` carries the next page alone on `2.1` (ATIP-0028@3.0, D78).** `@monotide/atip` stops
  auto-appending the redundant `"the next page"` step to `meta.next` for tools that declare `contractVersion` `"2.1"`,
  keeping it unchanged for `"2.0"` tools.
- **`atip::check` and `atip check` (`L1.paging`) follow ATIP-0028@3.0.** `page.next-cursor-without-step` applies only to
  `2.0` answers; on `2.1`, omitting a next-page step in `meta.next` passes while any cursor step still present must
  match `meta.page.nextCursor` and the request arguments, and a cursor step without `nextCursor` stays refused.
  `L1.paging` constructs the next-page request directly from the first request's arguments and `meta.page.nextCursor`
  when `meta.next` omits the step, so page 2 and `CURSOR_INVALID` argument-binding probes still run.
- **The generated client takes only a whole envelope** (added to this entry on 2027-01-02). Up to 0.28.1 it asked of
  `meta` the `contract`, and the `schemaVersion` where there was `data`. Now an answer whose `meta` lacks one of `contract`,
  `contractVersion`, `schemaVersion`, `tool` and `toolVersion`, or whose `error` lacks one of `code`, `message`,
  `retryable` and `refused`, is the failure `foreign`. A server of this contract sends them all; a stub in a test often
  does not.
- **`Catalog`, `Core` and `Authorization` name the services they need, `Catalog<R>`** (added on 2027-01-02). A function
  from `Catalog` to `Catalog` written without `R` gives `Catalog<unknown>`, and a handler made of it no longer
  typechecks: write `<R>(catalog: Catalog<R>): Catalog<R>`.

## TypeScript 0.28.1 (2026-12-31)

- **`ToolFailure.message` returns `this.details.message`.** `ToolFailure` extends `Data.TaggedError("ToolFailure")` with
  `{ code, details }` and previously left `Error.prototype.message` empty (`""`), so `catchTag("ToolFailure",
  ({ message }) => ...)`, `String(failure)`, and `Cause.pretty` read an empty string. Adding `override get message()`
  returns `this.details.message` without changing `toJSON()` or `UndeclaredFailure.message`.

## atip-check 0.29.1 (2026-12-30)

- **`L0.mcp-revision` aligns with ATIP-0012 1.1 and 2.1.** Probes `initialize` with `protocolVersion: "2026-07-28"`
  instead of `"2025-11-25"`, so a deployment that translates older MCP revisions in front of a `2026-07-28` server
  passes `L0.mcp-revision` while still refusing any `2026-07-28` `initialize` handshake with `-32602`, any non-current
  `_meta` version with `-32022`, and any missing `clientCapabilities` with `-32602`.

## atip-check 0.29.0 (2026-12-30)

- **New check `L1.numbers` (ATIP-0019 2).** Probes every integer argument with `2^53`, `-2^53`, and `2^53 + 1` on every
  binding and fails if any value outside ±(2^53−1) is accepted or rounded into range instead of refused at the
  argument's pointer.
- **New check `L1.input-env` (ATIP-0034 3.2).** For CLI arguments declaring `cli.env`, verifies that an explicit value
  (via `--input` or flag form) beats the environment variable without `INPUT_CONFLICT`, and that omitting the argument
  fills it from `cli.env` when omitting it breaks no constraint.
- **New check `L1.input-dash-values` (ATIP-0034 1.2, 2.1).** Sends `-x`, `--help`, and `{not-a-file` as string values
  via `--input` and joined flag form and fails if they are misread as CLI flags, `--help`, or `--input` framing errors.
- **Fix exponential JSON diff in `L1.http-openapi` and CLI answer comparisons.** Removed the duplicate `cli::differences`
  helper (which traversed every shared object key twice per nesting level, `O(2^depth)`) and unified all callers on the
  linear-time `compare::differences` walker.

## TypeScript 0.28.0, crate atip 0.20.1 and atip-check 0.28.0 (2026-12-30)

- **A short MCP list says what each operation does (ATIP-0040 4.1).** With `mcpHandler`'s `describeOperations`, the
  `description` of a tool ends with one line for each operation, `<id>: <first sentence of its summary>`, so a client
  that is given few operations chooses without a `schema` call. A tool whose lines hold more than 4000 characters keeps
  the text it had. In Rust, `mcp::describe_operations` adds the lines and `mcp::is_description` judges them.
- **A server that serves callers differently says so (ATIP-0012 3.1, ATIP-0040 4.1).** `mcpHandler` marked every
  cacheable answer `public`, also where the embedder gives each caller its own tool, so a shared cache could hand one
  caller's list to another. With `perCaller`, `server/discover`, `tools/list` and the answers about skills are
  `private`. A server with one list for all changes nothing.
- `atip check` takes both descriptions, and `private` on `server/discover`.

## TypeScript 0.27.0, crate atip 0.20.0 and atip-check 0.27.0 (2026-12-30)

- **`@monotide/atip` exports what a server asks before the core does.** `constraintFailure(operation, args, naming?)` is
  the refusal of the first declared constraint that `args` break, with `naming` only among the constraints that name that
  argument. `routeResolver(catalog, base)` resolves a request path to its route (ATIP-0037 1.3), with the types
  `ResolvedPath`, `Route`, `RouteSegment` and `CatalogOperation`.
- **`mcpFillsKeys` takes constraints that name `idempotencyKey` (TypeScript).** `defineTool` refused them. The MCP
  catalog leaves the key out of them, out of `errors`, `required` and `rejects` as ATIP-0043 1 step 9 says; CLI and HTTP
  keep them. The server gives no key to a call that a declared rule would then refuse, so a handler never gets two
  arguments its rules forbid together. A validator that names the key is still refused.
- **An operation whose input requires `idempotencyKey` takes an MCP call without it** under `mcpFillsKeys`
  (TypeScript). The call was refused with `INVALID_VALUE`.
- **`L1.parity-catalog` accepts those removals** between an MCP server that gives keys and another binding.
- **List bounds (issue #255).** `jsonArgument` of an Effect Schema or zod schema with a minimum or maximum length of a
  list now derives `minItems` and `maxItems`, where `defineTool` refused the schema; a `Schema.NonEmptyArray` derives
  `minItems: 1`. The core judges them before the handler with reason `INVALID_VALUE`. The crate judges and merges them
  too, `Catalog::bounds_lists` says whether a catalog holds one, and `Catalog::needs_2_1` answers yes then.
  The contract's catalog schema lists the two members, and so do the components of every derived `openapi.json`.
- **A table from `schema` documents (crate).** `Table::from_documents` reads the tree, collection, operation,
  `schemas`, `errors` and `warnings` documents another program answers (`Documents::new(catalog)`) into a `Table`, so a
  tool serves those operations on the CLI and writes only the clap tree. Unknown members are ignored; a document that
  breaks its schema is `Problem::Document` with the operation and the member. `Table::error_registry` gives the registry
  rows a table holds.
- **`atip::input::INPUT_INVALID_REASONS` (crate)** is the closed list of reasons of `INPUT_INVALID`, with a meaning and a
  fix for each, for the row of a tool's error registry.
- **A later registry row replaces the one of its code (crate).** `Table::errors` and `Table::warnings` kept both rows.

## TypeScript 0.26.1 and crate atip 0.19.1 (2026-12-30)

- **A tool starts with a name that is not listed.** 0.26.0 and 0.19.0 refused to build a tool of contract `2.1` whose
  verb or collection name breaks ATIP-0018, so a tool that moves its names over several releases could not take them.
  `atip check` judges those names (`L1.names`), and a wrong declaration in `verbs` or `singular` is still refused where
  the tool is defined.

## TypeScript 0.26.0, crate atip 0.19.0 and atip-check 0.26.0 (2026-12-29)

- **Declared verbs and irregular plurals (D77).** `defineTool({ verbs })`, `defineCollection({ singular })`,
  `Table::verb` and `Collection::singular` declare them; a projection drops a word no operation of its binding uses. A
  tool that declares contract `2.1` is refused where it is defined when a verb or a collection name breaks ATIP-0018.
- **The example tool follows the words.** acme's `members.purge` is `members.prune`, and its tree declares `find`,
  `history`, `label`, `recent`, `roster`, `select`, `tag` and `test`.
- **`@monotide/atip` exports `CONDITION_STATUS`,** the HTTP status of each condition (ATIP-0014 Table T3).
- **New checks `L1.names` and `L1.verb-shapes`.** They read the `schema` tree, so the interface run, `--static` and
  `--static --spec` judge the names too. `L1.names` is an advisory for a tool that declares `2.0`; `L1.verb-shapes`, the
  shapes of `search` and of a transition, is an advisory for every tool.
- **New check `L1.help-length` (ATIP-0035 1.5).** The root `--help` of a tool is at most 10,000 characters. A longer one
  fails the level of a tool that declares `2.1`, and is an advisory for a tool that declares `2.0`.

## TypeScript 0.25.1 and crate atip 0.18.1 (2026-12-29)

- **The first line of `--help` says what `schema` answers now.** It promised every operation of `schema --json`, which a
  tool with groups no longer lists there. It names `schema <ID> --json` too, for one operation or collection.

## TypeScript 0.25.0, crate atip 0.18.0 and atip-check 0.25.0 (2026-12-29)

- **A tool with groups answers `schema` without arguments short on every binding (ATIP-0022 3.1).** The answer holds the
  groups, the collection summaries and the root operations, and `meta.next` names the step to the first collection.
  Before, only MCP answered so, and the CLI of a tool of 581 operations answered 125,000 characters. A tool without groups
  answers as before. The crate's `Catalog::schema_answer` gives the short tree and `Catalog::schema_step` its step.
- **Checker:** a short tree of a tool with groups is completed from the collection documents on the CLI and HTTP too.

## TypeScript 0.24.0, crate atip 0.17.0 and atip-check 0.24.0 (2026-12-29)

- **Groups of collections and guides of a collection (D75).** `defineTool({ groups })` and `defineCollection({ guides })`
  declare them; a projection drops a collection its binding lacks from its group, and a group left empty.
- **`schema` with `search` ranks alike in both libraries.** The words of the task, split and matched as the TypeScript
  package splits and matches them, are counted in an operation's summary, in its id and in its collection's summary; the
  answer is the operations with the best score, in declared order.
- **TypeScript `--help`.** An operation's help marks its required arguments, brackets an optional operand and ends with its
  first example as one command line; the root help lists collections under their groups.
- **Crate atip:** `Table::group`, `Collection::guides` and `doc::Group` are new, and so are the catalog rules
  `tree.group-collection-unknown`, `tree.group-collection-twice`, `tree.group-twice` and `collection.guide-unknown`. This
  breaks a struct literal of `TreeDoc`, `CollectionDoc`, `project::Collection` or `Catalog`: each has a new field.
- **Checker:** `L1.catalog` judges the groups and asks for `2.1` of a tool that declares groups or guides, and `L2.skills`
  fails a collection that names a guide `skills.list` does not list.

## TypeScript 0.23.1 and crate atip 0.16.4 (2026-12-29)

- **A refusal lists the declared arguments once (ATIP-0002 1.1).** When several arguments are missing or unknown,
  `error.expected` holds the list and the items of `details` no longer repeat it. Each item keeps its `field`, its
  `message` and its `suggestions`. A refusal of one argument is unchanged.

## Checker atip-check 0.23.0 (2026-12-28)

- **`atip check --deep --shard I/N` runs one of N parts of a deep run**, for a tool whose deep run does not fit one job.
  The operations are split by their ids, so the N parts hold every operation once. A part judges an operation as a whole
  run does: an operation the fixture has no request of is left out, not `unprovided` as `--tool-operation` reports it.
  The checks that judge no single operation run in every part. A part says `selected checks passed`, and its report names
  it in `only.shard`. A value that is not part `I` of `N` is `INPUT_INVALID` at `/shard`.

## TypeScript 0.23.0 (2026-12-28)

- **This breaks every host: hooks, stores and handlers are Effects (D74).** Each may need services of the host, and one
  request is one Effect, so its services, its span and its interruption reach every hook. No `AsyncLocalStorage` is needed.
  What a tool serves is unchanged. The bindings:

  ```ts
  // before
  export const fetch = fetchHandler(acme);
  process.exitCode = await runCli(acme, argv);
  await mcpHandler(acme, { stdio: true }).serveStdio(process.stdin, (line) => process.stdout.write(line));
  // after
  export const fetch = toWebHandler(fetchHandler(acme));
  process.exitCode = await Effect.runPromise(runCli(acme, argv));
  await Effect.runPromise(
    mcpHandler(acme, { stdio: true }).serveStdio(
      Stream.fromAsyncIterable(process.stdin, (cause) => cause),
      (line) => Effect.sync(() => void process.stdout.write(line)),
    ),
  );
  ```

  A host on Effect runs `fetchHandler(acme)(request)` in its own Effect and provides the request's services around it.
- **`authorize` succeeds to proceed and fails to refuse; `authenticate` fails where it answered `{ failure }`:**

  ```ts
  // before
  authorize: async ({ caller }) => ((await allowed(caller)) ? undefined : Denied.make({ message: "not yours" })),
  authenticate: async (request) => ({ failure: IssuerDown.make({ message: "try again" }) }),
  // after
  authorize: ({ caller }) =>
    Effect.flatMap(Effect.promise(() => allowed(caller)), (yes) =>
      yes ? Effect.void : Denied.fail({ message: "not yours" }),
    ),
  authenticate: (request) => IssuerDown.fail({ message: "try again" }),
  ```

  A hook that returned a promise wraps it: `Effect.promise(() => …)`. `requestMeta`, `session` and `observe` of
  `fetchHandler`, the `defect` hook of `handle`, `notify` of `McpHandler.handle` and the members of a `CliIo` answer
  Effects too; `readStdin` is an Effect, not a function.
- **The methods of `IdempotencyStore` and `PlanStore` are Effects that fail with the new `StoreFailure`,** and so is the
  `outcome` of a held key:

  ```ts
  // before
  settle: async (scope, answer) => { await database.settle(scope, answer); },
  // after
  settle: (scope, answer) =>
    Effect.tryPromise({
      try: () => database.settle(scope, answer),
      catch: (cause) => new StoreFailure({ cause }),
    }),
  ```

- **`call.emit` and `call.progress` are Effects:** write `yield* call.emit(event)`. Search for both names: `call.emit(event)`
  and `call.progress(message)` without `yield*`, and `await call.emit(event)`, compile and drop what they were given.
- **`tool.handle` and `tool.handleBatch` are Effects,** and the `lines` of a stream are a `Stream`.
- **A caller that leaves now stops its request:** the hooks, the read of the body, a read operation, a `plan` and the wait on
  a key. `observe` sees status `499`. A write or a `commit` that was entered runs to its end and finishes its key.
- **New exports:** `toWebHandler`, `StoreFailure` and the types `Authorize`, `Reservation` and `ServicesOf`.
  `AuthorizeAnswer` is gone.

## TypeScript 0.22.1, crate atip 0.16.3 and checker atip-check 0.22.3 (2026-12-28)

- **A `TIMEOUT` is answered `503` with its body, where it was `504` (D73).** Behind a CDN the `504` reached the caller as
  the CDN's own page. A tool that registers a `TIMEOUT` code now declares `contractVersion` `"2.1"`, on every binding,
  and its OpenAPI document lists the wait under `503`. A caller reads the code from the body as before.
- **The checker expects `503` of a tool that declares `2.1` and `504` of one that declares `2.0`.** A `2.1` tool still
  answering `504` fails `L0.http-status` once, with the package versions that answer `503`.
  Its parity checks excuse an MCP binding without `idempotencyKey` only where MCP takes it on no operation, since a 2.1
  tool may now be one whose server gives no keys.
- **A refused filter value of a field with a list of values answers `expected` with the list** (issue #318), as an unknown
  field or operator already did.
- Crate `atip`: `Catalog::openapi_for`, `Catalog::remembers_plans`, `outcome::timeout_status` and
  `check::TIMEOUT_504_FIX` are new; `outcome::condition_status` answers `503` for `TIMEOUT`.

## TypeScript 0.22.0 (2026-12-28)

- **`Catalog` and `CatalogOperation` say what their documents hold.** `tree`, `collections`, `document` and `schemas`
  are typed documents instead of `JsonObject`, and `deriveInput` answers an input document. Code that reads them
  compiles as before; code that builds a `Catalog` by hand needs the named members. What a tool serves is unchanged.
- **The client gives a stream event an `id` only when the server sent a string.** An `id` of another kind, which its
  type never allowed, is left out; before, it was passed on as sent.

## TypeScript 0.21.0 (2026-12-28)

- **This breaks every handler: what an operation's code is given is now one object, taken by name (D72).** Put the
  parameters in braces and name them `input` (the arguments) and `call` (the context, whose members are unchanged):

  ```ts
  // before
  defineOperation(spec, (args, context) => deploy(context.caller, args.environment));
  // after
  defineOperation(spec, ({ call, input }) => deploy(call.caller, input.environment));
  ```

  The same holds for a destructive `plan` (`{ call, input }`) and `commit` (`{ call, input, plan }`, where `plan` was the
  second parameter), and for `reconcile`, `context` and `resolve` (`{ call, input }`; the second parameter of the last two
  was the request, now `call`). A handler that takes no parameter stays as it is. `authorize`, `inspect`, `text`, a
  validator's `check` and the hooks of the bindings take one value, as before. The old shape does not compile; in
  JavaScript it reads `undefined`, so search for each `defineOperation`.
- **`Asked`, `AskedCommit` and `AskedEarly` are the types of these objects,** for code written apart from its declaration.
- **The declarations that print as documents are type aliases,** so one is a `Json` value as it is: `ArgumentDocument`,
  `CliFacts`, `CollectionSpec`, `QueryRegistry`, `QueryField`, `QueryLimits`, `Relation`, a field declaration, a step, a
  warning and the registry rows. Declaration merging can no longer add members to them. Nothing a tool serves changes.

## TypeScript 0.20.0 (2026-12-28)

- **More of `@monotide/atip` is Effect's own modules, and it asks for a newer Effect and Node.** The package now depends
  on `@effect/platform-node-shared` for the Node and Bun file system, paths and stdin. The peer range of `effect` is
  `^4.2.2` (it was `^4.2.0`) and `engines.node` is `>=22.19.0` (it was `>=22.2.0`).
- **A decimal multiple passes `multipleOf` (ATIP-0020 2).** An argument with `multipleOf: 0.1` refused `0.3`, `0.7` and
  `12.1`, because the division in binary floating point gives no integer. It is now checked in decimal.
- **The frontmatter of a guide's `SKILL.md` is written as `encoding/Yaml` writes it (ATIP-0053 1).** For a description
  that YAML reads plain, the bytes are as before. Any other may now be quoted or not where it was the other way, and one
  of several lines is a block scalar, so that file's `digest` and `size` change with it.
- **MCP over stdio answers a last line that has no line break**, which it dropped, and ends a line at a bare carriage
  return too. A line that is no JSON is answered `-32700` by itself, as before.
- **An NDJSON `--input` batch ends a line at a bare carriage return too**, and skips as blank only a line of spaces and
  tabs.
- **A file operation that fails in `filePlanStore`, or in `readFile` and `readStdin` of `processIo()`, throws Effect's
  `PlatformError`** where it threw Node's error, which is its cause. `atip-client` reports the same messages.
- **`skills.list` refuses as `CURSOR_INVALID` a cursor that is not base64url as a whole.** A character outside the
  alphabet was skipped before.
- **The fetch handler answers a `HEAD` without a body on failures too.** Its status and headers are unchanged.
- **An event a handler emits after its run has ended is dropped.** It could follow the `end` line before.
- **A body over `input.maxBytes` is answered even when its source's `cancel` never settles or rejects.** It held the
  answer up, or turned it into a 500.

## TypeScript 0.19.0 (2026-12-28)

- **A deployment chooses the `ttlMs` of `tools/list` and `server/discover` (ATIP-0012 3.1, ATIP-0040 4.1).** `mcpHandler`
  of the TypeScript package takes `discoveryTtlMs`, in milliseconds, for both results. Without it they stay at 60000.
- **The generated client refuses output of an unknown major (ATIP-0004).** An answer or stream whose `schemaVersion`
  has a major that no output of the operation had when the client was generated is the failure `foreign`; a newer minor
  is read, and so is a failure without `data`. A table row of `connect` now ends in those majors: generate the client
  again.

## Checker atip-check 0.22.2 (2026-12-28)

- **`L1.parity-answers` compares every operation document that `schema` answers with as the catalogs are compared (issue
  #308, ATIP-0025 1.1, 2.1).** A fixture that lists `schema {"operation":"items.list"}` failed at an argument's `cli` for a
  tool that declares `2.1`, though `L1.parity-catalog` passed it. The keys an MCP server gives and a `planDigest` it does
  not show may differ there too.
- **`L2.destructive-commit` accepts a commit whose effect is out of reach and that names what it made.** The plan of a
  request to a remote service (a comment to post) covers no state that the commit changes, so the same preview answers
  the same plan after it, and the check failed the tool for that. A commit whose `data` has a member the preview's had not
  is now taken at its word, with a note; one that says no more than its preview still fails.

## Checker atip-check 0.22.1 (2026-12-28)

- **`L1.parity-answers` lets the `examples` of `schema` differ (ATIP-0025 1.1).** A fixture that lists
  `schema {"operation": "schema"}` failed at `/data/examples` for a tool whose bindings serve different operations,
  though `L1.parity-catalog` passed it. That answer's document is now compared as the catalogs' are; every other member,
  and the `examples` of other operations, must still be equal.

## TypeScript 0.18.1 and crate atip 0.16.2 (2026-12-27)

- **A refused query names every violation of the query profile (ATIP-0002 1.1, #298).** The TypeScript package answered
  with the first violation of `where`, `sort` or `include` alone. `error.details` now lists all of them, as the crate
  does; the top level is still the first one's. `id` with `parent`, and `limit` with the limits of relations, are listed
  the same way.
- **A name that is not known comes with the nearest known ones (ATIP-0024 2.1, #299).** The TypeScript package left
  `suggestions` out for an argument, a query field, an operator, a sort path, a relation and a relation's option or field
  path. In both libraries a name that shares no character with the given one is no longer suggested (`-x` named `id`),
  and operators are compared without their `$`, so `eq` suggests `$eq` and `$lt` no longer suggests `$ne`.
- **A missing argument lists every declared one in `expected` (ATIP-0002 1.1),** which the TypeScript package left out.
  When a request has several problems, the top level carries the first one's `expected` and `suggestions` in both.

## Crate atip 0.16.1 (2026-12-27)

- **`redact` replaces the credentials inside a URL (ATIP-0006 1.1, #295).** An error's `received` kept
  `https://user:ghp_…@example.com/repo.git` and `https://example.com/x?access_token=…` as given. The userinfo of every
  URL in the string and the values of its parameters that are named for a secret or look like a token are now
  `<redacted>`; the rest of the URL stays readable.

## TypeScript 0.18.0, crate atip 0.16.0 and checker atip-check 0.22.0 (2026-12-26)

- **Over MCP, `schema` without arguments no longer lists the operations of collections (ATIP-0022 3.1).** `tools/list`
  names every operation already, so the answer keeps the root operations and the collections, and its `meta.next` holds
  the step to the first collection's operations, `{"operation":"schema","arguments":{"collection":"<name>"}}`. The CLI,
  HTTP, `search` and collection documents answer as before. The TypeScript package and `Catalog::schema_answer` of an MCP
  catalog answer so; a tool built on the crate adds `Catalog::schema_step` to `meta.next`.
- **A tool's `description` says how to reach a collection's operations (ATIP-0040 4.1).** atip-check 0.22.0 holds
  `tools/list` to the new text, so a tool built on an earlier library fails `L1.mcp-tools-list` until it is rebuilt. The
  server's `instructions` say that the call finds operations, no longer that it lists every one.
- **atip-check takes a short or a whole MCP tree.** It completes a short one from the collection documents and judges it
  as before. A tree that leaves out some of the entries of collections' operations and not all of them, or anything on
  the CLI or HTTP, fails `L1.schema-answers` in a deep run.
- **`atip check` sends a write only as the fixture lists it (#277).** An open write with no listed request was sent over
  HTTP without a credential with its declared example, and a `notRun` write with no `ok` request was run with it, so the
  write could be carried out. Such an open write is now left out and named in `skipped`, and such a `notRun` write is
  `unprovided` in `L1.not-run`: list an `ok` request for it.
- **SQLite's `-shm` file is not an effect (#278).** A read of a database in WAL mode moves a mark in it, and
  `L0.refusal-effects` and `L1.idempotency` reported a request that wrote nothing. A `-shm` file beside its database is
  no longer compared; the database and `-wal` still are.
- **`schema` with `search` finds words of any script (#288).** The TypeScript package split a task on everything but
  `a-z0-9`, so a task written in Korean, Japanese, Russian or accented Latin matched nothing. Words are now runs of
  letters and digits of any script, and outside ASCII two letters make a word, in the Rust crate too. A task in one
  language still does not find a summary in another.
- **A deep run over HTTP or MCP no longer hangs on macOS.** Two servers started at once could each hold the other's output
  open, and the run waited for a server that it kept itself. The checker now starts one process at a time.

## Checker atip-check 0.21.0 (2026-12-25)

- **A deep run can take a part of the checks (`--check`) or of the tool's operations (`--tool-operation`).** A named
  check runs whatever its level, so a tool of L1 can hold its destructive operations to `L2.destructive-stale`, and a
  finding of a long run can be judged again in seconds. The report names the choice in `only`, and its verdict is
  "selected checks passed", never that the level is met. A named check brings the checks whose requests it rests on. A check that the binding never runs, and an operation the
  tool's catalog lacks, are refused.

## TypeScript 0.17.4, crate atip 0.15.0 and checker atip-check 0.20.0 (2026-12-25)

- **A secret shown once need not be shown again (ATIP-0043 1 step 3).** A tool that keeps no invitation code or one-time
  link could not answer a repeated `idempotencyKey` with its first answer. It now declares the string with
  `format: "password"` in an optional member of the output, and a repeat may leave that member out.
- **The pairing of `commit` and `planDigest` need not be declared (ATIP-0041 1.3).** The text asked for two `requires`
  constraints that the two arguments already imply. `L1.constraints` failed a tool built with the TypeScript package, which
  refuses such a request and declares nothing.
- **A step of a `delete` is not sent without one of its arguments (ATIP-0037 4 step 5).** `Step::to_http` and
  `renderHttpStep` dropped an argument that a `DELETE` cannot carry. They now refuse, the crate with the new
  `RenderError::BodyArgument`. `L1.input-unknown` and `L1.check-order` had asked a `delete` over HTTP to refuse an
  argument that never reached it.
- **`L2.idempotency-key` tries more than one other payload.** It sent one, and failed the tool when that value named
  nothing or was refused as input before the key was compared. It now sends that value under a fresh key too: refused the
  same, it goes on to the next value, and it notes an operation that takes none of them. It keeps the form of a code or
  an id, and also changes a string with a `pattern`, so more operations are judged.
- **`L2.work` asks for an unknown id of the tool's own form** when `nosuch-xyz` is refused as input.

## Checker atip-check 0.19.3 (2026-12-25)

- **A deep run over HTTP or MCP no longer keeps a server per request it continues (issue #282).** The server of a page and
  the next, a preview and its commit or a write and its repeat ran until the end of the run, so a tool with 70 paged
  requests needed 15 GB and was killed. It now stops once the check goes on to the next one.

## TypeScript 0.17.3 (2026-12-25)

- **A generated client works on Lynx (issue #281).** Lynx tells header names apart by case and looked for `Content-Type`
  beside the client's `content-type`; it found none, added `text/plain`, and a server refused every call with a body
  (`415`). The client now writes `Content-Type`. A stream operation ended as `cut` before its first event, because
  Lynx counts a reply as read once its `body` was looked at; the client now reads such a reply as one text. A `fetch` of
  your own that looks up `headers["content-type"]` finds it under `headers["Content-Type"]`.

## Checker atip-check 0.19.2 (2026-12-24)

- **A value probed against its domain no longer breaks a constraint (issue #274).** `L1.domains` put it into one request,
  so an argument the constraints forbid there failed a tool that answered `CONSTRAINT`, and a value outside the domain
  passed a tool that only held the constraint. The value now goes into the covered request, or else into the first that
  keeps the constraints with it, those on `commit` and `planDigest` included: an example of a `read`, or an `ok` or
  `preview` request the fixture lists of a write. A write is never sent as an example. Where none does, the value is not
  sent, and `skipped` names the operation, the argument and the constraint.
- **A list that needs an argument and holds one item asks for no `paged` entry (issue #275).** `L1.paging` asks it with
  the arguments of the fixture's `ok` requests, without their `limit`, `cursor` and `all`. A list of at most one item
  leaves nothing to page; a longer one has to page. An operation that pages and is no `read` is asked with its `ok` and
  `preview` requests alone.

## TypeScript 0.17.2 (2026-12-24)

- **A generated client takes `undefined` for an argument that may be left out**, at any depth, so a caller under
  `exactOptionalPropertyTypes` that holds `string | undefined` passes it as it is. The client sends nothing for it, as
  before. Answer types stay exact. A named type that answers and inputs share, and that has such a member, now has an
  input form, `<Name>Input`. Generate the client again: `--check` reports the old file.

## TypeScript 0.17.1 (2026-12-24)

- **The key an MCP server makes from `callIdentity` holds the operation id.** Two operations with equal arguments were
  given one key when the identity was not of one call, so a handler that passed `idempotencyKey` on could answer the
  second as a repeat of the first. The store of the package keeps them apart by operation already. A redelivery that
  spans the upgrade gets another key and runs again.

## Crate atip 0.14.0 and checker atip-check 0.19.1 (2026-12-24)

- **A tool that declares `2.1` for the keys its MCP server gives is no longer failed over HTTP** (atip-check). With no
  operation that declares `planMemory`, a refused `schema` request was expected to answer `meta.schemaVersion` `2.0`.
  The checker now takes the minor the tool declares (ATIP-0004 2.4).
- **A Rust tool can declare that** (crate atip): `Catalog::mcp_fills_keys` makes `contract_version` answer `2.1`, so the
  refusals, error entries and OpenAPI document of HTTP say so too. The crate neither gives a key nor leaves
  `idempotencyKey` out. **Breaking** for a caller that builds a `Catalog` naming every field.

## TypeScript 0.17.0, crate atip 0.13.1 and checker atip-check 0.19.0 (2026-12-24)

- **`mcpHandler` takes `hidePlanDigest`** (TypeScript). With `session`, the connection is shown no `planDigest` for the
  operations that declare `planMemory` (ATIP-0041 1.7). A digest it sends all the same is used as before. Replicas then
  need one `plans` store between them.
- **The catalog and envelope rules accept an MCP server that shows a party no digest** (crate atip): its catalog may lack
  the `planDigest` argument of an operation with `planMemory`, and its previews `data.planDigest`. No public item
  changed.
- **`atip check` accepts such a server** (atip-check), on MCP alone and beside another binding. Where nothing but the
  digest could have shown what a commit did, the commit is taken at its word.

## Checker atip-check 0.18.2 (2026-12-24)

- **A run that takes long says what it waits for (issue #268).** A deep run printed nothing until its end. `atip check`
  now writes progress lines to stderr, never to stdout: one when the tool has not answered a request for 10 seconds, with
  the time of the run, the check, the operation, the binding and how long the wait has lasted, again each time the wait
  has doubled; and one every 60 seconds with how many operations of the current check are done. A line holds no argument
  and no variable, so no credential of a fixture.
- **`atip check --quiet`** writes none of them.

## Checker atip-check 0.18.1 (2026-12-24)

- **A tool whose plan notes have nowhere to be is no longer failed (issue #265).** Where `planMemory.directory` lies under
  `.git/` and the fixture makes no repository, the tool rightly remembers nothing and keeps `planDigest` in its commit
  step (ATIP-0041 1.6). 0.18.0 expected the step to leave it out. The probes of the memory are now `unprovided`; make the
  repository with `prepare` to have them run.

## TypeScript 0.16.0 (2026-12-24)

- **`planMemory` of `defineOperation`, the stores `memoryPlanStore` and `filePlanStore`, and the party of each
  binding:** `sessionEnv` of `defineTool` on the CLI, the `session` option of `fetchHandler` and `mcpHandler`.
- **`mcpFillsKeys` of `defineTool`:** the MCP catalog has no `idempotencyKey` and the server gives one;
  `handle(message, notify, { callIdentity })` makes one call delivered twice run once.
- **`shortForm`, `shortForms` and `matchShort`,** and `resolve` of `defineOperation`, which gives an argument that takes
  digits its whole value before anything reads it: the fingerprint, the plan digest, every step and the handler.
- **The generated client** lets an operation with `planMemory` commit without `planDigest`.

## Crate atip 0.13.0 (2026-12-24)

- **`planMemory` in the catalog:** `Op::remembers`, `doc::PlanMemory`, `Catalog::contract_version`, and the rules of the
  checks: a commit may leave `planDigest` out. The crate keeps no plans; a tool that declares it keeps its notes.
- **`match_short`, `short_form` and `short_forms` (ATIP-0056).**
- **Breaking:** `OperationDoc` and `Op` gain `plan_memory`, and `StreamLine::Start` gains `contract_version`.
- **Edition 2024, `sha2` 0.11 and `jsonschema` 0.67.** `rust-version` stays 1.99. **Breaking** for a caller that uses
  `jsonschema`'s own types: `compile`, `problems_of` and `contract_registry` give and take those of 0.67.

## Checker atip-check 0.18.0 (2026-12-24)

- **It checks the minor 2.1.** A tool declares one minor on every answer; an operation with `planMemory` may commit
  without `planDigest`, its preview writes under its `directory` alone, and on the CLI the checker commits as the party
  of a preview, as another one, as none and a second time. The fixture names the variable of the party in the new member
  `sessionEnv`; without it those probes are `unprovided`. Parity accepts an MCP server that gives idempotency keys and
  takes no `idempotencyKey`.
- **A deep run over HTTP or MCP starts far fewer servers, so a tool that starts slowly is judged in a fraction of the
  time (issue #260).** The requests that change nothing, those of a `read` operation and those that must be refused
  before an effect, now share a server, at most one per job; a request that may write still has a server and a copy of
  the state of its own. The copy of a shared server is measured before and after every request, and a request whose
  answer its history could have caused is asked again of a new server; where the two answers differ, the check fails on
  the first and says both (a limit on requests is a note). The fixture needs no new member. A `serve.url` without
  `{port}` is run with one job.
- **What a deep run no longer sees is a fault that only the first request of a process shows,** in a request that shares
  a server (the `schema` documents of the operations among them). Requests that may write, `L1.deterministic`, `L1.steps`
  and the raw requests that do not share still go to new processes.
- **The report says how many servers the run started and how long they took to be ready:** the new member `data.servers`,
  `{started, readyMs}`, and a line of the text report. The CLI has neither.
- **A server that answers its readiness probe with a `5xx` is not ready yet.** It was taken as ready on any status. The
  checker now asks again until the time limit of the fixture, and the run that never gets another status says which.
- **A finding about an HTTP or MCP answer that is no envelope shows what came instead:** the first 500 characters of the
  answer and the last lines of that server's stderr, control characters escaped. The fixture's credentials and every
  `env` value of 8 characters or more, and the password of one that is a URL, are taken out, of startup errors too.
- **It is built on Rust edition 2024 with `sha2` 0.11, `jsonschema` 0.67 and `nix` 0.32.** It can judge differently from
  0.17.0 where `jsonschema` fixed itself since 0.47: a `$ref` in a `oneOf` or `anyOf` under an `$id` is resolved against
  that `$id`, and a meta-schema that requires format assertion now asserts `format`.

## TypeScript 0.15.0 (2026-12-23)

- **The generated client checks every answer when the app asks for it (D71).** `atip-client generate` takes
  `--decoders <file>` and writes a second file, of Effect schemas. `createClient({ baseUrl, decode })` checks the data of
  each success, stream event and stream end with it, and `--check` compares both files. A missing required member or a
  value of another JSON type fails; what a newer server adds passes and is kept. `@monotide/atip/generate` gains
  `decoderSource`. `@monotide/atip/client` still imports neither `effect` nor `zod`.
- **A call may fail with a new code, `malformed`,** which names the operation and the member. A caller whose `switch`
  covers every code of `ClientError` adds one case.
- **In answer types, a union selected by a member has one more arm: that member alone, typed `Unlisted`,** which
  `@monotide/atip/client` exports. It holds with and without decoders, for unions of `anyOf` as of `oneOf`. An
  exhaustive `switch`, a member read without narrowing the kind, a `Record` keyed by it, or an assignment to a closed type
  of the caller's own no longer compiles until it handles the arm. Input types stay closed; where an input differs from the answer type of the
  same name, it is `<Name>Input`.

## The minor 2.0 of the contract (2026-12-23)

- **The 55 specifications of `atip/2` and the grammar ATIP-0000 are `candidate`, and the minor `2.0` is a closed list
  (ATIP-0004 5.3, D70).** Nothing changes for a tool: `meta.contractVersion` stays `"2.0"`, and no rule is new. A conformance
  claim may now cite the specifications. From here on, a new MUST that a conforming tool can fail needs `atip/3`. An
  addition, and a MUST that binds only documents declaring `2.1`, need `2.1`. The text of `2.0` is at the tag `v2.0`.
- **A minor may correct a sentence that contradicts another of the minor before it, or that no tool can meet (ATIP-0004 2.1).**
  Every tool that passes the checks of that minor has to pass them still.
- **The gate of `candidate` asks for a check for every MUST, or the reason why no program can judge it (ATIP-0000 4.1).**
- **The `Location` of a `201` identifies the created item, whether or not the collection declares a `get` (ATIP-0014 2,
  issue #248).** Tools already answer so. A caller looks for `get` in the catalog before it reads that URL.
- **Reserving an idempotency key that the refusal frees again is not an effect (ATIP-0008 2.1, issue #250).** ATIP-0043 already
  asks a tool to do so.
- **The class in `idempotency` is that of the work itself, as if the operation took no `idempotencyKey` (ATIP-0008 3.1).** The
  sentence could be read both ways for an operation whose key is optional. Such an operation is `appends` when its repeat
  creates another record, since a caller may repeat a `replay-safe` operation without a key, and the TypeScript client
  marks its lost call `retryable`. ATIP-0043 1 step 5 already told a keyed operation that is not `replay-safe` apart. The
  reference tool had `deploys.create` wrong and now declares `appends`.
- The rows of the nine registries are `beta`.

## Checker atip-check 0.17.0 (2026-12-23)

- **New fixture key `keyStore`: the files that hold the tool's idempotency keys (issue #250).** A refused request that gave a
  key reserves it and frees it again, which changes the bytes of a database file and nothing it holds.
  `L0.refusal-effects` failed such a tool. It now accepts a change of the listed files after a refusal of a request with a
  key, unless it is a dry run or a preview, or the refusal is
  `IDEMPOTENCY_KEY_CONFLICT`. Any other refusal, and any other file, is judged as before.
- **`L1.input-missing` over HTTP and MCP leaves out a required argument whose `cli.env` the fixture's `env` sets.** Only a
  command line fills an argument from the environment (ATIP-0034 3.2), so 0.16.1 passed over a fault there.

## TypeScript 0.14.0 (2026-12-23)

- **`mcpHandler` takes the tool's own lines for the server's `instructions` (issue #254).** The new option
  `instructions` is put after the library's first line, which still points at `schema`. A tool that rewrote the answer to
  `server/discover` can drop that code. The crate needs no option: `discover_result` returns the value, and a tool adds
  its lines to `instructions` there.

## Checker atip-check 0.16.1 (2026-12-23)

- **Six command line checks no longer stop at the first request they can judge (issue #247).** `L0.no-prompt`,
  `L1.input-conflict`, `L1.input-framing`, the comma lists of `L1.argv-grammar`, `L1.malformed-argv` and `L1.argv-order`
  passed a tool whose fault was on a later operation. A tool that passed 0.16.0 may now fail.
  - `L0.no-prompt` sends every `missingValue` request and, for each other operation the fixture or an example gives a
    request of, that request without its first required argument. A `--deep` run sends writes too: each must refuse.
  - `L0.no-prompt` and `L1.input-missing` no longer leave out an argument whose `cli.env` the fixture's `env` sets. A tool
    that took the value from there failed.
  - `L1.input-conflict` gives an argument twice with two values in every compared request, and `L1.argv-grammar` judges
    every comma list. A write with `dryRun` is now judged with it.
  - `L1.input-framing`, `L1.malformed-argv` and `L1.argv-order` judge how argv and `--input` are read, on one operation
    or option of each kind. The rows of `approaches/checker.md` say which.

## TypeScript 0.13.0, crate atip 0.12.0 and checker atip-check 0.16.0 (2026-12-23)

Raise the library before the checker.

- **A batch whose items carry `idempotencyKey` runs each item once (ATIP-0047 2.5, issue #212).** Until now the package
  ignored the key of an item, so a repeated batch ran again. An item now replays, conflicts and settles as the single
  request with that key does. Three things follow for a tool that takes both a batch and a key:
  - The `data` of a keyed item is what a single request answers, with the default field selection applied.
  - An item whose answer a single request would refuse to send, such as accepted work without a work id, fails.
  - The answer given to `IdempotencyStore.settle` holds `unchanged: true` beside the envelope when the operation found its
    work done. Fix, for a store of your own that checks or picks the members of an answer: keep that member.
- **Field selection follows the output that answers (issue #208).** An operation with several report outputs cut every
  answer by the `fields` of the first output that declared some. Now each answer is cut by the `fields` and `default` of
  the output its `output` names, and an answer of an output without `fields` is not cut. A requested path that no output
  selects is refused before the handler runs, with every declared path in `expected`. A path that the answered output does
  not select, though another does, is refused after the handler on a `read`, a dry run or a preview; after a write or a
  commit the answer is given whole, without `meta.fields`. Fix, for a tool that relied on one declaration cutting every
  output: declare `fields` on each output that is to be cut.
- **More JSON Schema forms state a `create`'s `id` (issue #207).** A record that requires `id` and holds strings, such as
  `z.record(z.enum(["id"]), z.string())`, is accepted, and so is a root `$ref` into its own `$defs`.
- **The `$defs` of a JSON Schema output are published as named schemas.** They were left in place while each `$ref` to
  them was rewritten to a schema that did not exist. `defineTool` now refuses a `$ref` that resolves to nothing, and a
  `$defs` name that another schema of the operation holds. Fix: name the schema in `spec.schemas`, or rename the entry.
- **A stream is resumed with `cursor` on every binding (ATIP-0045 1.4).** The paragraph of ATIP-0050 on the
  `Last-Event-ID` header is withdrawn. Neither library ever read the header. A caller sends the last event `id`, or over
  MCP the `nextCursor` of the `end` envelope.
- **The checker judges nine obligations that nothing checked before.** Each was already in the specifications.

  | Rule | Fails when | Fixture |
  |---|---|---|
  | `L0.unverifiable` (new) | A check operation answers `ok: true` over an empty scope | `emptyScope`; without it the rule does not apply |
  | `L0.step-secrets` (new) | A `hint` or `meta.next` carries a credential in its arguments | None |
  | `L0.help-schema` (new) | Help names `<tool> schema --json`, and the tool does not answer it | None |
  | `L2.stream-resume` (new) | A stream operation with `cursor` opens a stream after an unknown position, or repeats or skips an event | An `ok` request of the operation |
  | `L1.http-method` | A `QUERY` list answers a `Link` with `rel="next"` | `paged`, as before |
  | `L1.catalog` | A code in both registries has two meanings | None |
  | `L1.constraints` | An operation without `constraints` refuses with the reason `CONSTRAINT` | None |
  | `L2.mcp-tasks` | Two monitors use one work id | None |
  | `L2.idempotency-key` | A keyed batch sent twice runs again | `keyedBatches`, required of an operation with a batch and a key |

- **Every MUST of the specifications names its check (`spec/coverage.json`).** A row holds the sentence, the checker rules
  and tests that judge it, what they do not reach, or why no program can judge it. The specification check refuses a MUST
  without a row.
- **Sentences that contradicted their own specification are corrected.** ATIP-0005 1.1 excepts `meta.contract` from the
  rule on unknown strings. ATIP-0022 5.2 lets an operation list a finer code registered in place of `INPUT_INVALID`.
  ATIP-0035 1.3 forbids at L0 to name `<tool> schema --json` in help without serving it. ATIP-0043 1 step 5 binds the
  caller, because a tool cannot tell that two keys mean the same work.
- **How to read the `Location` of a `201` is stated (ATIP-0014 2, issue #243).** When `get` requires an argument besides
  `id` and `parent`, read the item there with `QUERY` and the values of `meta.context`.

## TypeScript 0.12.0 (2026-12-23)

- **A typed TypeScript client for any atip/2 server (issue #195).** `atip-client generate <url> --out <file>` reads the
  OpenAPI document and the operation documents of a running server, or a file saved with `atip-client pull`, and writes one
  file with a function for each operation. A call answers the data or one failure, typed by the codes of the operation.
  `--check` fails when the file no longer matches the server. The server may be written in any language. The generated file
  imports only `@monotide/atip/client`, which has neither `effect` nor `zod` in it.
- **`@monotide/atip/generate`** exports the two halves of the command, `readCatalog` and `clientSource`, for a script that
  has the server's handler in the same repository.
- **`IdempotencyStore.markUnknown` changes only an `in-flight` row.** A `settle` that threw may still have stored its
  answer, and the package then calls `markUnknown`. A store of your own that overwrites any row loses that answer. Fix:
  add the condition on the state.

## TypeScript 0.11.0, crate atip 0.11.1 and checker atip-check 0.15.1 (2026-12-23)

Raise all three together, then record `openapi.json` again. No document changes verdict, and no recorded OpenAPI document
changes.

- **The published JSON Schemas are written by a generator (issue #197).** They stay normative, and each keeps its path,
  its `$id` and its definition names. Their layout differs, and some keywords are spelled another way, such as `{}` for
  `true`. Fix, for a tool that compares the files as text: take the new files.
- **The wire shapes of `@monotide/atip` are Effect Schemas (issue #197).** The package exports the same names. Three
  changes break code that uses them:

  | Break | Fix |
  |---|---|
  | A member of `Wire` is an Effect Schema, not a zod schema | Replace `Wire.x.safeParse(value)` with `wireProblems(Wire.x, value)`, or decode with Effect Schema and `onExcessProperty: "error"` |
  | `wireProblems` takes an Effect Schema | Pass a member of `Wire` or an Effect Schema, not a zod schema |
  | The 32 document types, such as `Envelope`, and `Json` are readonly | Copy a document before changing it; type a list as `ReadonlyArray` |

- **A problem line may be worded differently.** `wireProblems` and the functions of `@monotide/atip/validate` still return
  one `/pointer message` line per problem. Fix, for a test that compares the message: test whether the list is empty.
- The crate and the checker change no API and no rule.

## TypeScript 0.10.1 (2026-12-23)

- **A store of idempotency keys that fails is answered, not thrown (issue #241).** `tool.handle` threw what `reserve`,
  `claim`, `settle`, `release` or `markUnknown` threw, with the text of the store in it. The caller now gets `INTERNAL`
  without that text, and the `defect` hook gets the error. The message says whether the request started nothing or
  whether nobody knows. An answer that cannot be settled marks its key unknown, so a repeat reconciles. A tool that
  wrapped its store against this can take the wrapper away.

## TypeScript 0.10.0, crate atip 0.11.0 and checker atip-check 0.15.0 (2026-12-23)

Raise the library and the checker together. `L1.mcp-tools-list` compares each description with the one of the contract, so
the checker of one side fails a tool of the other.

- **An MCP tool's description no longer sends a model to the whole listing (ATIP-0040 4.1, revision 3.0; issue #230).** It
  said to call `read` with `{"operation":"schema"}` to discover the operations, though the `enum` of `operation` names them
  all. A model then read the whole listing before each call. The description now points at the `schema` entry of the one
  operation, and at the listing only when no name fits. In an evaluation with one model and four requests, the runs that
  read the whole listing went from 8 of 8 to 0 of 12, and every answer was right.
- No operation, argument or answer changes. A tool that builds `tools/list` with the package or the crate changes nothing.

## TypeScript 0.9.2 (2026-12-23)

- **A refused second run keeps an unknown key (ATIP-0043 1 step 8, revision 4.0).** A `replay-safe` operation without
  `reconciliation` runs again when a repeat finds the outcome under its key unknown. When that run was refused, as a
  destructive commit is with `PLAN_STALE` after the first one already deleted, the key was released, and another payload
  under it started new work. The key now stays unknown. What changes for callers: the commit of a new preview under that
  key is `IDEMPOTENCY_KEY_CONFLICT`. Fix: see what the first request did, then use a new key. A refused first request
  still leaves its key free.

## Checker atip-check 0.14.0 (2026-12-23)

A Rust tool raises the crate `atip` to 0.10.0 first: on an earlier version, a `destructive` operation that takes
`idempotencyKey` fails `L2.destructive-key`.

- **`L2.destructive-key` sends three more exchanges (ATIP-0043 1 steps 2 to 4 and 8; issues #235 and #236).** Two commits
  of one plan with one fresh key at once must both answer the one commit. A commit of another plan under the key of a
  commit must be `IDEMPOTENCY_KEY_CONFLICT` at `/idempotencyKey`. After a commit refused for a stale digest, the commit
  with the right digest under the same key must commit. A tool author reserves the key atomically before the work, lets
  a repeat wait for it, and frees the key of a refused request.
- **For a user of the library:** `Driver::send_together` and `Runner::run_concurrently` take the copy to continue, or
  none for a fresh one.

## Crate atip 0.10.0 (2026-12-23)

- **A refused request leaves its key free (ATIP-0043 1 step 8, revision 4.0; issue #235).** `idempotency::run` settled
  every key as known or unknown, so a commit refused with `PLAN_STALE` kept its key, and the commit of the next preview
  under it was `IDEMPOTENCY_KEY_CONFLICT`. A refused request now releases the key it reserved; a refused repeat of an
  unknown outcome keeps it.
- **What changes for a tool author.** The work of `run` returns `(Value, Finish)` instead of `(Value, bool)`: for `true`
  give `Finish::Known`, for `false` `Finish::Unknown`, and for a refusal (`error.refused: true`) `Finish::Refused`.
  `Settled` has the new variant `Released`: a `Store` of its own removes the reservation on it, and a claim that waited
  on the holder then finds the key free.

## Checker atip-check 0.13.0 (2026-12-23)

Raise `@monotide/atip` to 0.9.1 first: a tool on an earlier version with a `destructive` operation that takes
`idempotencyKey` fails `L2.destructive-key`.

- **`L2.destructive-key` is new (ATIP-0043 1 steps 3 and 7, ATIP-0041 1.2; issue #232).** For each `destructive`
  operation that takes `idempotencyKey`, the checker commits with a key after a preview without one, and after a preview
  with the same one. Both must commit, and the commit repeated with its key must answer the first answer. A Rust tool
  claims the key for the commit alone, before it recomputes the plan, and leaves the key out of `Plan::inputs`.
- **`L2.idempotency-key` no longer judges a `destructive` operation.** It read only the `ok` and `async` entries of the
  fixture, so an operation with `preview` entries alone was `unprovided`.

## TypeScript 0.9.1 (2026-12-23)

- **A destructive commit may carry an idempotency key that its preview did not (ATIP-0041 1.2; issue #231).** The plan
  digest covered `idempotencyKey`, so a preview without a key and its commit with one were refused with `PLAN_STALE`
  every time. The digest now leaves the key out. An operation whose plan gives its own `digest` is not affected. What
  changes for callers: a digest from a preview with a key that 0.9.0 or earlier answered is stale. Fix: preview again.
- **The JSON pointer pattern reads any text in linear time (issue #227)**, as in crate `atip` 0.9.1.

## Crate atip 0.9.1 (2026-12-23)

- **The JSON pointer pattern of the schemas reads any text in linear time (issue #227).** `^(/([^~]|~[01])*)*$` could
  split a run of slashes in every way, so 26 slashes and a `~` took half a second and each slash more doubled it. The
  pattern is now `^(/([^~/]|~[01])*)*$` in `catalog.schema.json`, `envelope.schema.json` and `error.schema.json`. It
  accepts the same texts.
- **The dry run and the preview of an `async` operation are ordinary answers (ATIP-0044 1.1).**
  `atip::check::envelope_problems` required `meta.work` and the monitor step of them, as of accepted work. It now
  reports `meta.work` on them, as `work.on-other-operation`.
- **`atip::idempotency` says that a dry run takes no key (ATIP-0043 1 step 7).** `run` claims the key of any request it
  is called for, so a tool answers a dry run without calling it. No code changes.

## Checker atip-check 0.12.0 (2026-12-23)

Raise `@monotide/atip` to 0.9.0 first: a tool on an earlier version whose operation takes `dryRun` and `idempotencyKey`
fails `L2.dry-run-key`.

- **`L2.dry-run-key` is new (ATIP-0043 1 step 7).** For each operation that takes both arguments, the checker sends a dry
  run with a key, the write with the same key, then the dry run again. The write must do its work, and the key must not
  refuse the second dry run. A Rust tool passes when it answers a dry run without calling `atip::idempotency::run`.
- **`L2.dry-run` reads the `async` entry of the fixture.** An operation that accepts work and lists no `ok` request was
  `unprovided`. Its start request is now sent with `dryRun: true`.
- **`L2.work` no longer fails a dry run or a preview of an operation that accepts work (ATIP-0044 1.1).** It fails one
  that carries `meta.work`.

## TypeScript 0.9.0 (2026-12-23)

- **A dry run uses no idempotency key (ATIP-0043 1 step 7, revision 3.0; issue #223).** A request with `dryRun: true` and
  an `idempotencyKey` reserved the key and settled it with the dry-run report, so the write under the same key was refused
  with `IDEMPOTENCY_KEY_CONFLICT`. Now a dry run, and the preview of a `destructive` operation, neither reserves the key
  nor is compared with it. What changes for callers:
  - A repeat of a dry run runs again and reports the state of now, where it replayed the first report.
  - A dry run under the key of a write that is done is answered, where it was a conflict.
  - A key that 0.8.0 settled with a dry run stays bound to it in a store that persists. Fix: use a new key for the write.
- **`extensions` of a failure puts the tool's own members in `error` (ATIP-0004 3.1; issue #224).**
  `Blocked.fail({ message, extensions: { "x-acme-blocked-by": ["take_1"] } })` answers `error["x-acme-blocked-by"]`, and
  an item of `details` takes `extensions` too. The Rust crate has it as `Error::extension`. A name outside
  `^x-[a-z][a-z0-9-]*$` is a defect: `INTERNAL`, and the defect hook gets the name.

## Crate atip 0.9.0 (2026-12-22)

**Raising the version alone keeps the old answers: a clap tool makes three edits.**

1. Set `args_override_self(true)` on the root command, so that a switch given again is accepted.
2. Call `atip::argv_refusal(catalog, args)` after `atip::help::json_request` and before clap parses. When it returns a
   refusal, answer with it, and drop the tool's own mapping of clap's unknown, missing and repeated options.
3. When clap then refuses a value, call `atip::input::framing_refusal(spec, args, host)` first and answer with what it
   returns: the source of `--input` is read before the values (ATIP-0033 2.5).

`atip-check` 0.11.0 fails a tool without them at `L1.unknown-argument`, `L1.malformed-argv` and `L1.argv-order`.

- **One refusal for each malformed command line (ATIP-0033 2.4 and 2.5).** Each case is exit 2 and `INPUT_INVALID` with
  one reason and `field`, and of several faults the first in a fixed order answers. A caller that renders steps by
  ATIP-0034 4 sends none of these forms. What changes for callers of Rust tools:
  - `atip --bogus`, which answered `INPUT_INVALID`, answers `OPERATION_REQUIRED`, exit 2. Fix: name the operation.
  - A boolean given twice, which exited 2, is accepted.
  - `-h=1`, which exited 0, is `SYNTAX`, exit 2. Fix: give `-h`.
  - A missing value (was `INVALID_VALUE`) and a repeated option (was `CONSTRAINT`) are `SYNTAX` at `""`. Fix: read
    `SYNTAX`.
  - An empty or invalid option name, bundled letters, and an option after `--` with no position free (each was
    `UNKNOWN_ARGUMENT`) are `SYNTAX` at `""`. Fix: read `SYNTAX`.
- **Clap tools refuse joined and bundled short options.** `-tcore`, `-t=core` and `-ab`, which clap accepts for
  declared short options, are `SYNTAX`, exit 2. Fix: write `-t core`, `-a -b`.
- **`serde_json` is required at 1.0.157 or later (RUSTSEC-2026-0649).** The crate no longer resolves to 1.0.131–1.0.156, the range the advisory covers.
- **Every `401` drops `Accept-Query` (ATIP-0037 2.2, revision 4.0).** A `401 INVALID` or `401 EXPIRED` on a route that takes `QUERY` carried `Accept-Query: application/json`; only `401 MISSING` was exempt. Now no `401` carries it, whatever its reason.
- **`cat.argument-type-differs` is scoped as ATIP-0027 1.3 says.** The rule compared every argument name across the whole catalog and skipped any argument with a `cli` object, so a switch `--commit` in one operation and a valued `--commit <SHA>` in another passed. Now a `boolean` or `cli.count` argument holds its name tool-wide, any other argument within its collection (root operations together), and on the CLI two collections that show the same value name must agree; a `cli` object no longer exempts an argument.
- **`REPLAYED` is a reason of `AUTHENTICATION_REQUIRED` (ATIP-0002 4.3, revision 3.1; issue #164).** A credential that was valid once and is presented again (a replayed signature, nonce or one-request proof) is `401` with `error="invalid_token"` in its challenge, `refused` `true`, `retryable` `false`, as `INVALID` and `EXPIRED` are, and carries no `Accept-Query`. The exchange checker accepts the reason where it accepts `INVALID` or `EXPIRED` and judges its challenge for `error="invalid_token"` the same way.

## Checker atip-check 0.11.0 (2026-12-22)

Raise `atip` to 0.9.0 or `@monotide/atip` to 0.8.0 first: a tool on an earlier version fails the rules on malformed argv.

- **Malformed argv is judged (ATIP-0033 2.4 and 2.5).** `L1.malformed-argv` and `L1.argv-order` are new.
  `L1.unknown-argument` reads the reason, `field` and `expected` of the refusal, `L1.argv-grammar` gives a switch twice,
  and `L1.input-framing` gives `--input` no value. A recorded exchange whose argv is malformed holds that refusal
  (`cli.malformed-argv`, in place of `cli.unexpected-operands`).
- **A boolean or a count that declares `cli.valueName` fails `L1.catalog` (ATIP-0033 5.2; issue #214).** Fix: drop the
  value name.
- **`L2.idempotency-key` sends another payload that the operation's `Input` accepts (issue #213).** The check appended
  `z` to the first string argument, so an argument with a `pattern` or an `enum`, or an integer at its maximum, was
  answered `INPUT_INVALID` and a correct server failed. It now sends the fixture's second `ok` request of the operation
  when that differs from the first, else it changes one value inside its domain, and never one with a `pattern`. When
  neither is possible, the report notes that the conflict was not examined. Fix: list a second `ok` request.
- **`serde_json` is required at 1.0.157 or later (RUSTSEC-2026-0649).** The checker no longer resolves to 1.0.131–1.0.156, the range the advisory covers.
- **`rust-version` is 1.100.1.** The workspace toolchain moved to Rust 1.100.1 (a patch release that fixes an `Iterator` inference regression), so building the checker from source needs 1.100.1 or later. The library `atip` keeps its floor of 1.99.
- **`REPLAYED` is accepted as the reason of the `401` for an invalid credential (ATIP-0038 Table T10 step 1, revision 3.3; issue #164).** `L0.http-authentication`, `L1.http-authentication` and the order probe of an invalid credential accept `INVALID`, `EXPIRED` or `REPLAYED`, and a `Bearer` challenge without `error="invalid_token"` is judged the same for all three.
- **Shortened registry meanings of `FIXTURE_INVALID` and `SCRATCH_UNAVAILABLE` (ATIP-0015 1.1, revision 2.1; issue #167).** Both entries in `atip schema` now keep `meaning` within 120 characters, with the fuller explanation in `fix` and `reasons`.

## TypeScript 0.8.0 (2026-12-22)

- **One refusal for each malformed command line (ATIP-0033 2.4 and 2.5).** `runCli` judges the form of all of argv
  before it converts a value or reads `--input`, and of several faults the first in a fixed order answers. A caller that
  renders steps by ATIP-0034 4 sends none of these forms. What changes for callers of TypeScript tools:
  - `schema members get`, which exited 0, is `SYNTAX`, exit 2. Fix: `schema members.get`, the one spelling of ATIP-0035 2.
  - An undeclared short option (was `SYNTAX`) is `UNKNOWN_ARGUMENT` at `/<letter>`. Fix: read `UNKNOWN_ARGUMENT`.
  - An undeclared long option beside another fault, which answered that fault, is `UNKNOWN_ARGUMENT`. Fix: read
    `UNKNOWN_ARGUMENT`.
  - `--json=true` and `--help=1` (were `UNKNOWN_ARGUMENT`) are `SYNTAX` at `""`. Fix: give the flag alone.

## TypeScript 0.7.0 (2026-12-22)

A handler that fails with a code its operation does not declare is answered as a defect, a nested object argument comes
from its schema, and an idempotency key is bound to the document the caller sent (issues #205 and #211). A tool that
relies on a behaviour of 0.6.0 named below must change before it upgrades.

- **Under one key, an argument left out and the same argument given empty are one request (ATIP-0019 1.1, ATIP-0043
  1).** For an argument without a schema default, leaving it out and giving `false`, a count of `0` or `[]` conflicted;
  now the repeat replays, where the empty value decodes to itself (a list turned into a `Set` still conflicts). **A
  write that clears a list with `[]` can therefore be answered by the replay of an earlier request under the same key,
  and not run.** Fix: a handler that tells an absent argument from an empty one takes an enum or an argument of its own.
- **A code of another operation, or of `defineTool({ errors })`, is answered as `INTERNAL` (ATIP-0022 5.2).** Fix: list
  the error in the operation's `errors`. With the answer also moves: a key that this failure released or settled now
  stays `unknown`: a repeat reconciles, and is refused for good when the reconciliation has no `reconcile`, or, for a
  `replay-safe` operation without a `reconciliation`, runs the work again, so **the handler runs a second time**; a
  reconciler that fails so answers the `REQUIRED` code and no longer settles the key; HTTP answers `500` and the CLI
  exits `1`; a stream operation whose handler refused before its first event now starts a stream that ends in `INTERNAL`
  (a refusal of its context resolver answers one `500` envelope); without a defect hook, a line appears on stderr.
- **A core code the operation neither implies nor lists is answered as `INTERNAL`**, such as `UNVERIFIABLE`, or
  `PLAN_STALE` without `commit`. Fix: list it, such as `errors: [CoreErrors.UNVERIFIABLE]`. With the answer also moves:
  a key that this failure released or settled now stays `unknown`: a repeat reconciles, and is refused for good when the
  reconciliation has no `reconcile`, or, for a `replay-safe` operation without a `reconciliation`, runs the work again,
  so **the handler runs a second time**; a reconciler that fails so answers the `REQUIRED` code and no longer settles
  the key; HTTP answers `500` and the CLI exits `1`; a stream operation whose handler refused before its first event now
  starts a stream that ends in `INTERNAL` (a refusal of its context resolver answers one `500` envelope); without a
  defect hook, a line appears on stderr.
- **A code in no registry is `INTERNAL` without its message and data**, which the answer kept. Fix: define the error and
  list it in the operation's `errors`. With the answer also moves: a key that this failure released or settled now stays
  `unknown`: a repeat reconciles, and is refused for good when the reconciliation has no `reconcile`, or, for a
  `replay-safe` operation without a `reconciliation`, runs the work again, so **the handler runs a second time**.
- **An `INTERNAL` a handler returns says only `an unexpected defect`, carries no data and leaves its key `unknown`**,
  where it was answered as written and settled the key. Fix: declare a code of your own for what a caller can act on.
- **A reconciler's `INTERNAL` no longer settles the key.** The repeat is refused with the operation's `REQUIRED` code and
  the key stays `unknown`. Fix: answer `{ outcome: "unknown" }`, or a declared code.
- **A domain keyword outside the profile is refused at every depth (ATIP-0020 2).** A hand-written domain with a `$ref`
  or an `anyOf` below the first level of `properties` was published, and Effect Schema merged an `allOf` of a
  hand-written domain into its node; now `defineTool` throws, naming the member. Fix: remove the keyword, or make the
  check a validator.
- **A member named after an inherited property, such as `toString` or `__proto__`, is a member like any other.** A closed
  domain or a map of a `json` argument accepted it with any value, `--input` took a `__proto__` member without refusing
  it, and `fields` left a `__proto__` key out of the data. Now each is judged as any other member or argument, and
  `fields` keeps the key. No action needed.
- **`Schema.Literals` of one value is published as that value's `enum`**, in an argument and in an output; an argument of
  it was refused as a union. No action needed.
- **A zod pattern with the flag `i`, `m` or `s` is refused (ATIP-0020 3)**, on a plain argument too. It was published
  without the flag; now `defineTool` throws, naming the flag. Fix: write both cases, as in `[Aa]`, and drop the flag.
- **A key is bound to the document sent, not to the decoded arguments (ATIP-0043 1 step 1).** Two dates, sets or maps
  looked alike, so a second write got the first answer and never ran, and other `fields` got the first selection. A
  stored key still replays when every argument decodes to itself and the request gave no `fields`. A key stored for a
  date, a number read from a string, a trimmed string, a transformed default or a request with `fields` answers
  `IDEMPOTENCY_KEY_CONFLICT`, whose hint to use a new key would start the work again. Fix, for a tool with a store of
  its own (`memoryIdempotencyStore` keeps no key over a restart): before the upgrade, let those keyed requests end;
  after it, look for the first effect before using a new key.
- **New: `jsonArgument(schema)` of `@monotide/atip/effect` and `@monotide/atip/zod`, and `UndeclaredFailure`.** The
  schema of a nested object is published as the argument's domain, the handler gets the decoded value, and `defineTool`
  refuses what a domain cannot say. `defect` and `observe` receive an `UndeclaredFailure` with the operation and the
  code. The `\d` and `(?:` of a library's pattern are now written the profile's way, so zod's date, time and email
  strings and Effect's `Schema.BigInt` define, and Effect decodes `Schema.Date`, `Schema.URL` and `Schema.BigInt` from
  what a caller sends.
- **`REPLAYED` is in the registry of `AUTHENTICATION_REQUIRED` (ATIP-0002 4.3, revision 3.1; issue #164).** `coreErrors` lists the reason `REPLAYED` (a credential that was valid once and is presented again) beside `MISSING`, `INVALID` and `EXPIRED`, so the `schema` answers of a tool carry it; a handler that refuses a credential with it answers `401` with `error="invalid_token"` like `INVALID` and `EXPIRED`.
- **An error never carries an empty `expected` or `suggestions` (ATIP-0002 2).** An operation that takes no arguments refused an unknown one with `expected: []`, which the envelope schema rejects (it requires at least one item); every deep `L0.envelope` check of such an operation failed. Now an empty list is left out, in the error and in each of its details.
- **A handler's `401` drops `Accept-Query` (ATIP-0037 2.2, revision 4.0).** A handler that failed with `AUTHENTICATION_REQUIRED` on a route that takes `QUERY` answered `401` with `Accept-Query: application/json`; the `401`s of `authenticate` already had none. Now no `401` carries it.

## TypeScript 0.6.0 (2026-12-22)

`defineTool` and `defineOperation` refuse two declarations that break the contract (issue #199). A tool that makes
neither serves the same catalog and answers as before. One that does now throws when it is declared, naming the
operation and the rule, and must change before it upgrades.

- **A `create` answers the created item with a top-level string `id` (ATIP-0018 1.5, ATIP-0014 Table T3).** `defineTool`
  refuses a collection's `create` without `async` when the data of a report or artifact output, or the end result of a
  stream output, can be no object or can lack a required string `id`: missing, optional, nullable, not a string or nested
  (`{ channel: { id } }`). One branch of a `oneOf` or `anyOf` that lacks it is enough. With `dryRun`, one output that has
  it is enough. Fix: answer the created item as an object with `id` at the top level. The rule reads the published JSON
  Schema, so `id` must be required and a string there: a zod `.transform()` publishes no type until
  `.pipe(z.string())` follows it, and an Effect Schema `id` with a decoding default is published as optional (a zod
  `.default()` stays required and passes).
- **Field selection cannot drop that `id` (ATIP-0030 1.1).** A report output of such a `create` that declares `fields`
  with `records: ""` must list `id` in `fields.keep`. Fix: list `id` in `keep` and remove it from `paths` and `default`
  (`?fields=id` still works). A dry-run report without `id` cannot keep it: drop its `fields`.
- **A `dryRun` `create` whose one output is a union of the created item and the dry-run report is refused**, although its
  real answer carries `id`. Fix: declare two outputs, one for the item and one for the report; give each a `when`
  (ATIP-0022 7 rule 7); and name the output in the handler's answer (`answer(data, { output })`), or the operation
  answers `INTERNAL`.
- **`IDEMPOTENCY_KEY_CONFLICT` is declared only with `idempotencyKey` (ATIP-0022 5.2, ATIP-0043 1 step 4).**
  `defineOperation` refuses the code in `errors`, in a validator's `error` and in a constraint's `code` of an operation
  that does not take the key. Fix: drop the code, or take `reserved.idempotencyKey`. An operation that takes the key and
  is neither `read` nor `replay-safe` also declares `reconciliation`; a stream operation cannot take the key, so it
  drops the code.

## Checker atip-check 0.10.3 (2026-12-22)

- **Exempt built-in `schema` operation `examples` from `L1.parity-catalog` (ATIP-0025 1.1; issue #200).** When two bindings of one tool expose different subsets of operations (such as `valueType: "path"` omission under ATIP-0025 2.1, authorization filtering under ATIP-0022 2.1, or a binding allowlist), each binding's `schema` examples honestly name operations and collections reachable on that binding. `L1.parity-catalog` now omits `examples` when comparing `schema` while continuing to compare all other fields of `schema` and `examples` of every other shared operation.

## Crate atip 0.8.1 (2026-12-21)

- **Resumable stream `event.id` and SSE `id:` framing (ATIP-0045 1.1, ATIP-0050 1.1; issue #193).** `Catalog::openapi` includes optional single-line `id` on `<operation>.StreamItem` `Event` arms, `atip::http::sse_event` emits `id: <item.id>` on `event` items carrying a valid single-line `id`, and `atip::http::{is_valid_stream_event_id, sse_event_id_problem}` expose the shared validation rule used by `atip::check::http_exchange` and `atip-check`.

## Checker atip-check 0.10.2 (2026-12-21)

- **Aligned with `atip` 0.8.1 and ATIP-0045/0050 1.1 (issue #193).** `L1.http-openapi` derives `<operation>.StreamItem` `Event` with optional `id`, and `L2.http-sse` delegates SSE `id:` validation to `atip::http::sse_event_id_problem`, accepting matching `id:` lines on `event` items while rejecting missing, mismatched, duplicate, or non-`event` `id:` lines.

## TypeScript 0.5.3 (2026-12-21)

- **Handler `context.emit(event, { id })` for resumable streams (ATIP-0045 1.1, ATIP-0050 1.1).** `OperationContext.emit` now accepts optional `{ id }` (validated with `isValidStreamEventId`), emitting `{ type: "event", id, data }` and matching SSE `id:` framing end-to-end.

## TypeScript 0.5.0 (2026-12-06)

- **A stream is observed exactly once, however it ends.** `observe` was told only when the loop that sends a stream's events
  finished, so a throw inside it (an event that cannot be written as JSON, a `requestMeta` that throws on the end line) skipped
  it. The stream's client now sees the stream fail, and `observe` gets the status `200` it started with and the thrown value as
  `error`; a client that cancels the response is observed at that moment, and the loop stops at its next event.
- **`authorize` is given a frozen copy.** The `request` it receives (`arguments` and the echoed document included) is a deep copy
  of arrays and plain objects, frozen: a hook that writes to it throws in strict code and changes nothing the handler, a later
  item of a batch or an idempotency fingerprint sees.
- **The derived OpenAPI document marks its selector unions, so a generated client reads a selector value a later minor adds
  (ATIP-0052@3.0, a major revision).** A generator (swagger_parser) matches the arm of a `oneOf` by the values of every
  member of the arm, so `binding: "websocket"` in a `schema` tree answer matched no arm of `atip.catalog.data` and the decode
  threw (`Expected exactly one AtipCatalogData variant. Matches: []`). `bundleContract` and `openApi` now apply
  `markUnions` (exported from `bundle.ts`): a `oneOf` in a component whose arms are objects that all declare one member as a
  string `const` or `enum` gets a `discriminator` (`atip.catalog.data` by `kind`, `atip.catalog.output` by `kind`,
  `atip.catalog.constraint` by `rule`, `atip.batch-report.item` by `status`, `atip.stream-line` by `type`, a stream's
  `<operation>.StreamItem` by `type`, and a tool's own such unions). Its default is the arm that lacks the selector (an
  output that is a report has no `kind`), else a last arm `Unknown` that requires the selector and allows only a string no
  arm names (a `pattern` that excludes the names), so the arms stay mutually exclusive for a validator that ignores
  `discriminator`. No arm and no component is changed. Enums stay closed and typed; a value a later minor adds to one is for
  the generated client to keep open with its generator's options (swagger_parser: `unknown_enum_values`,
  `unmatched_union_values`, `unknown_discriminator_values` set to `preserve`). The arms of a `<operation>.StreamItem` are
  titled `Start`, `Event` and `End`. A tool that serves a recorded `openapi.json` must record it again: the checker compares
  the served document with the derivation (L1.http-openapi). The recorded OpenAPI documents of `examples/http` changed, and
  the hosted schemas did not.

## Crate atip 0.8.0 (2026-12-06)

- **The derived OpenAPI document marks its selector unions, so a generated client reads a selector value a later minor adds
  (ATIP-0052@3.0, a major revision).** `Catalog::openapi` now marks its unions as `openApi` does in the TypeScript package: a
  `oneOf` of object arms selected by a string `const` or `enum` member (`atip.catalog.data`, `atip.catalog.output`,
  `atip.catalog.constraint`, `atip.batch-report.item`, `atip.stream-line`, a stream's `<operation>.StreamItem`, a tool's
  own) carries a `discriminator`; its default is the arm that lacks the selector (a report), else a last arm `Unknown` that
  requires the selector and allows only a string no arm names, so the arms stay mutually exclusive for a validator that
  ignores `discriminator`. No arm and no component is changed. Enums stay closed and typed. The arms of a `StreamItem` are
  titled `Start`, `Event` and `End`. A tool that serves a recorded `openapi.json` must record it again: the checker compares
  the served document with the derivation (L1.http-openapi). The recorded `examples/http` documents changed; the embedded
  schemas did not.

## Checker atip-check 0.9.0 (2026-12-06)

- **`L1.http-openapi` compares the served document with the derivation of ATIP-0052@3.0.** The derived OpenAPI document of
  `atip` 0.8.0 marks its selector unions (a `discriminator`, and a last arm `Unknown` where every arm requires the selector;
  ATIP-0052 1.1 item 5, unions; a major revision), so a tool that serves a recorded `openapi.json` of an earlier derivation
  fails the check until it records the document again.

## TypeScript 0.4.4 (2026-12-05)

- **A refusal of the package repeats nothing the caller sent (ATIP-0006 1.1, decision atip-COL).** No refusal that input
  validation, framing or a binding produces carries `received`, and no `message`, `hint`, `suggestions` or `details[]` item
  repeats a value of the request: a CLI word, an HTTP body, query string or `Idempotency-Key`, the arguments of an MCP call,
  an element of a batch, a control argument, a key of a document. The messages name the argument and the rule that broke
  (`id must match ^[A-Za-z0-9._~:@-]+$`), not the value; `suggestions` come from the catalog's names only. An unknown
  operation, collection, guide, tool, argument, operator, field, sort path or relation says that "this" one is unknown; the
  message of `IDEMPOTENCY_KEY_CONFLICT` and of the reconciliation refusal names no key; the stale plan digest, a cursor and
  the control arguments are not repeated. `observe` and `RequestContext.defect` hold no input value either (a value a host
  throws is passed unchanged). The hint of `WRONG_TOOL` is the step of the operation without `arguments`: they were not
  read, and the hint of `CURSOR_INVALID` is prose, not a restart step with the request's arguments. A tool's own `defineError` failure may still set `received`, for a value it knows holds no secret. The recorded answers
  of `examples/` changed with the messages.
- **A refusal of a member of a nested object argument names that member.** An error inside a `json` argument that holds an
  object reports the deepest pointer (`/host/harness`) with the reason of that member: `MISSING_ARGUMENT` for a required
  member the object lacks, `INVALID_VALUE` for a member of the wrong type or outside its domain.
- **No `Accept-Query` on a `401`.** The tool never added it to an `AUTHENTICATION_REQUIRED` answer; a test now holds it for
  every reason (ATIP-0037 2.2).

## Crate atip 0.7.0 (2026-12-05)

- **A refusal of the crate repeats nothing the caller sent (ATIP-0006 1.1).** `input`, `fields`, `query`, `help`, `plan`, `mcp`,
  `http` and the `schema` answer no longer set `received` on what they refuse, and their messages name the argument and the
  rule, not the value (`no route matches this path`, `an argument the operation does not declare`, `the value is not one of the
  values this argument takes`). `Error::received` stays for a tool's own refusal. The hint of `WRONG_TOOL` is the step of the
  operation without `arguments` (`mcp::wrong_tool` lost its `arguments` parameter), and `SchemaRefusal::error` lost its
  `arguments`. The hint of `CURSOR_INVALID` is prose (`cursor::Reason::error` and `cursor::expired` take no
  arguments): it no longer repeats the request. `mcp.not-object-received` became `mcp.not-object-echo`: a `NOT_OBJECT`
  carries none.

- **The preview step of `PLAN_STALE` is the first page of the new plan.** `plan::preview_step` dropped `commit` and `planDigest`
  from the request; a commit of a paged preview carries a `cursor` (ATIP-0041 1.5), which the step kept, so the recovery resumed
  a position of a plan that is gone. It now drops `cursor` too and keeps `limit`, `all` and `fields` (ATIP-0041 1.3). The rule
  `preview.stale-next-arguments` judges the same, so a step that keeps the cursor fails it, and `L2.destructive-stale` with it.
- **`atip::check::generator_advisories`.** It names what a generator cannot type in the schemas of a catalog's operations
  (outputs, events and the derived `Input`), which the derived OpenAPI document copies as they are: `not`,
  `patternProperties`, `propertyNames` inside an `anyOf` or a `oneOf`, a `type` array of several types and an `enum` with
  an object or an array among its values. One line `oas.generator-keyword: <operation> <JSON Pointer in its schemas
  answer>: <what>` each, sorted; advice, never a failure (ATIP-0052 1.1 item 5, revision 2.1; issue #83). On acme it names
  `Member.badge`, `Member.note` and `Member.attributes` of the four operations that answer a `Member`, and the `filter` and
  `scope` arguments of `filters.test`.
- **`408` for `BODY_TIMEOUT`.** `outcome::failure_status` answers `408` for `INPUT_INVALID` with the new reserved reason
  `BODY_TIMEOUT`, as ATIP-0014 Table T3 now says (a request body not complete in the time a server bounds, ATIP-0038 2.1);
  the exchange checker reads the same status, and the reason is a framing reason (`field` `""`). A derived OpenAPI document
  does not declare it: bounding the time is a server's option, not an operation's.

## Checker atip-check 0.8.0 (2026-12-05)

- **`L0.no-echo`, a MUST at L0.** An answer to a probe of the input rules the checker sends (an unknown key, a wrong type, a
  missing argument) fails when its `error` or an item of `details` carries `received`: the framework answers it, and
  repeats no value the caller sent (ATIP-0006 1.1). An answer a tool gives from its own handler is never judged; its own
  code may carry `received` (the fake tool's `ITEM_NOT_FOUND` does, and passes). `L1.mcp-resolution` no longer asks for `received` on `NOT_OBJECT` and wants the hint of
  `WRONG_TOOL` without arguments (ATIP-0040 1.4). `L1.http-method` no longer asks for `Accept-Query` on any `401`
  `AUTHENTICATION_REQUIRED`, whatever its reason, not only `MISSING` (ATIP-0037 2.2).

- **`L1.generator-schemas`, a SHOULD on HTTP.** Each keyword `atip::check::generator_advisories` names in the catalog is an
  advisory of this check, with the operation and the pointer; the check never fails the level. The checker has 97
  rules with `L0.no-echo`, two more than 0.7.0 (ATIP-0052 1.1 item 5; issue #83).

## TypeScript 0.4.3 (2026-12-05)

- **`authenticate` may answer `{ failure }`: a credential that cannot be checked.** When the issuer's keys or a directory are
  down, `authenticate` returns `{ failure: IssuerDown.make({ message, retryAfter? }) }`, a `ToolFailure` of a code registered
  on the tool whose condition is `UNAVAILABLE`. The request is answered `503` (the code's status, `Retry-After` when
  `retryAfter` is given, `Cache-Control: no-store`), without `meta.operation` and without `WWW-Authenticate`, with the
  `requestMeta` members, and `observe` sees it; on every route, an open route and the discovery routes included, so a request
  that presents a credential is never taken for one without a caller. A failure of another code, of a code in no registry or
  that is no `ToolFailure` is a defect: `500` `INTERNAL` with the fixed message, the value to `observe`'s `error`. A
  `{ refused }` credential stays `401` (ATIP-0038 1.4, ATIP-0017 1.1). `fetchHandler` also sends `Retry-After` on any
  `429`, `503` or `504` it raises itself when the failure has `retryAfter`.

## TypeScript 0.4.2 (2026-12-05)

- **The preview step and hint of `PLAN_STALE` drop the `cursor`** of the commit request, as the crate does (ATIP-0041 1.3).
- **`defineTool({ authorize })`: one authorization check, before every operation, on every binding.** The core asks
  `authorize({ operation, binding, caller?, request, arguments })` after the input document passed validation
  (ATIP-0038 Table T10 step 11) and before any code of the operation: before the `context` resolver, an idempotency key, a
  handler, a stream or accepted work; on a CLI batch for every item before any item runs. It answers `undefined` to
  proceed or a `ToolFailure` of a code in the tool's registry, which is the envelope, HTTP status, MCP result and CLI exit
  of a handler that refused before any effect. It fails closed: a throw, a rejection, no answer within the new
  `authorizeTimeout` (ms), any other answer and a failure of a code in no registry answer `INTERNAL`, and the operation does not
  run. `schema`, `skills.list` and `skills.get` are not passed to it unless `authorizeDiscovery: true`; `tool.authorizes`
  says whether a tool has the hook. `RequestContext.defect` receives the value a handler, resolver or `authorize`
  threw. `AuthorizeRequest` and `AuthorizeAnswer` are exported.
- **An `INTERNAL` answer for a throw no longer carries the thrown text.** A throw of a handler, a `context` resolver,
  `authorize` or `authenticate` answered `an unexpected defect: <message>` (and the problem's `detail`), which could hold a host
  name or a credential; it now says `an unexpected defect`, and the thrown value goes to `RequestContext.defect` and
  `observe`'s `error` only.
- **`fetchHandler({ requestMeta, observe })`.** `requestMeta(request)` returns `x-` members added to the `meta` of every
  envelope and problem of the request (a key outside `^x-[a-z][a-z0-9-]*$` answers `500` `INTERNAL`); `observe(event)` is
  called once per response with the operation, status, `error.code` and, for a defect, the value thrown, and cannot change the
  response (its own throw goes to `console.error`). A throw of `authenticate` is now answered `500` `INTERNAL` instead of
  rejecting the handler (ATIP-0038 1.2). `Observation` is exported.
- **`fetchHandler({ bodyTimeout })`: a deadline for the whole body.** A request body not complete within `bodyTimeout` ms
  (default `30000`, a positive finite number, counted from when `fetchHandler` receives the request until the last byte) is
  refused `408` with `Connection: close`, `INPUT_INVALID`, reason `BODY_TIMEOUT`, `field` `""`, nothing of the body
  echoed; its reader is cancelled, the handler does not run and `observe` is told. A slow body no longer holds a request open
  without end. The deadline is the handler's: no operation lowers it. The time counts from the receipt of the request, so a slow
  `authenticate` spends it: size `bodyTimeout` for the slowest `authenticate` plus the slowest body accepted. The checks that need
  no body (method, media type, query string, a declared length over `maxBytes`) come first and keep their status. `BODY_TIMEOUT` is in the registry of `INPUT_INVALID`,
  so the `schema` answers list it (ATIP-0038 2.1, ATIP-0014 Table T3, ATIP-0002 4.3).
- **The body bound is documented:** an operation that declares no `maxBytes` has `65536`, applied to every HTTP body, MCP
  call and CLI `--input` (ATIP-0019 6.1, ATIP-0022 5.1); no operation is unbounded. A test holds a chunked body without
  `maxBytes` to it.

## TypeScript 0.4.1 (2026-12-05)

- **`bundleContract(document)` for an OpenAPI document written elsewhere.** It returns a copy of the document in which
  every `$ref` to a published `$id` (in `components.schemas`, in an inline schema under `paths`, anywhere) names the
  component `atip.<file>.<def>`, with those components added in the typed profile, as `openApi()` derives them
  (ATIP-0052 1.1 item 5). The input is not changed, and a document that already has a component named `atip.*` is
  refused. A tool that writes its own document (one not derived by `openApi()`) carries the contract's schemas with no
  `$ref` to a published `$id` and no copy of the conversion.

## Crate atip 0.6.0 (2026-12-05)

- **The `id` of an operation on an item is required, and a table row cannot say otherwise.** The projection took an item
  operation whose `id` operand clap does not require (as `approaches/rust.md` 4 recommends) and whose row does not say
  `required`, and gave it an optional `id`; the catalog it built then failed `cat.verb-id`, and so did `L1.catalog`. The reserved
  shape fixes `id` as required on `get`, `update`, `delete` and the actions `on: "item"` (ATIP-0018 1.5 and 2, ATIP-0019 4.1), so the projection now
  makes it required, and a row that says `ArgRow::required(false)` for it is refused with a `Problem::Table` naming the
  operation (issue #81).
- **`error.field-frame` accepts `"/<index>"` for a batch element that is not an object.** When the request holds a CLI
  batch with an element that is not an object, a `NOT_OBJECT` refusal must name the first such element (`"/1"` for
  `[{…}, 3]`), and `""` fails it; a framing failure of a document that is neither an object nor an array stays at `""`
  (ATIP-0002 4.3, ATIP-0047 1.2; issue #91). The reader of `--input` already answered `"/<index>"`.
- **The derived OpenAPI document is self-contained and typed.** `Catalog::openapi` no longer leaves a `$ref` to a published
  `$id` (the answers of `schema` and `skills.get` were `https://atip.chorok.dev/2/catalog.schema.json#/$defs/data` and
  `…/guide.schema.json`, which a generic OpenAPI tool cannot resolve): it holds the contract's schemas it names, and those
  they refer to, as the components `atip.<file>.<def>` (`atip.catalog.data`, `atip.guide`), with
  `additionalProperties: false` and `patternProperties` turned into `additionalProperties: true` (a client ignores a
  member it does not know), `not` and `propertyNames` dropped, a `type` array of several types turned into a `oneOf`
  and the constraint-only branches of an `allOf` dropped. A client generated from the document (swagger_parser 2.4.0
  for Dart) comes out with `SchemaSchemaAnswer`, the catalog data and `Guide` as typed classes. The schemas of
  `schema/` and the `schemas` answer are unchanged, and an operation's own schemas are copied as before (ATIP-0052 1.1
  and ATIP-0004 2.5.1, at revisions 2.0 and 3.1; issue #83). The document of acme grows from 67 to 130 components.
  The check `oas.components` compares a served document with this derivation, so a tool that still serves the
  published `$id` references fails it. A root operation or collection named `atip` is refused by the projection
  (`Problem::Unsupported`) and by the catalog rule `cat.atip-prefix-reserved`, since the components of its operations
  would begin with the contract's `atip.`.

## Checker atip-check 0.7.0 (2026-12-05)

- **`L0.http-order` cites the steps it judges.** `ATIP-0038` 1 steps 1, 3, 4, 6, 7, 9 and 10 (its L0 steps), not
  the whole table, which also holds the L1 route and reassembly steps and the L2 `Idempotency-Key` step. The judgement is
  the same; the `rules` member of its result changes.
- **`L2.batch` sends a batch with an element that is not an object.** The answer must be `INPUT_INVALID`, reason
  `NOT_OBJECT`, at `/<index>` of that element (ATIP-0047 1.2). `L0.error-field` follows: it refuses `""` for that case,
  and it no longer refuses `/<index>`; a seed `batchElementWhole` of the fake tool fails both (issue #91).
- **`oas.components` judges the bundled document.** A served `openapi.json` is compared with the one the crate derives, so
  a tool that still serves the document with the published `$id` references fails `oas.components` until it serves the
  derivation above (ATIP-0052 1.1 item 5; issue #83).
- **`L1.catalog` refuses a collection or a root operation named `atip`.** `cat.atip-prefix-reserved`: the components
  `atip.*` of the derived OpenAPI document are the contract's, and an operation's components begin with its id
  (ATIP-0052 1.1 item 5; issue #83).

## TypeScript 0.4.0 (2026-12-05)

- **`defineTool` refuses an operation on an item whose `id` is optional.** A `sharedArgument("id", …)` that is not
  required, on `get`, `update`, `delete` or an action `on: "item"`, built and declared an optional `id`; it now throws,
  naming the operation (ATIP-0018 1.5 and 2, ATIP-0019 4.1; issue #81). The reserved `id` was already required.
- **A CLI batch with an element that is not an object is refused at `"/<index>"`.** An array or NDJSON stream with an
  element that is not an object is refused with `NOT_OBJECT` at the first such element, as `BATCH_INCOMPLETE` names
  `"/<index>"`; a document that is neither an object nor an array stays at `""` (ATIP-0002 4.3, ATIP-0047 1.2; issue #91).
  An NDJSON stream with a value that is no object answered `NOT_JSON` at `""`.
- **`openApi()` derives a self-contained, typed document.** The same derivation as the Rust crate: the contract's schemas
  that `schema` and `skills.get` refer to are components `atip.<file>.<def>` in the typed profile, and no `$ref` names a
  published `$id` (ATIP-0052 1.1 and ATIP-0004 2.5.1, at revisions 2.0 and 3.1; issue #83). `defineOperation` and
  `defineCollection` refuse the name `atip`, whose components would be the contract's. The package carries the
  contract's schemas as the generated module `src/contract-schemas.ts` (`bun run scripts/contract-schemas.ts` rewrites
  it from `schema/`; a test fails when they differ).

## Crate atip 0.5.0 (2026-12-05)

- **A `list` that takes no `cursor` fails the catalog rules.** `cat.list-without-paging`: every `list` takes `limit` and
  `cursor` (ATIP-0028 1.1). Paging is mandatory, as the text says; the catalog rules only refused a `cursor` without a
  `limit`.
- **`atip::check::envelope_problems_without_catalog`.** The rules of `envelope_problems` that need only the envelope
  and its request (`meta.operation-absent`, `meta.operation-on-authentication`, `meta.operation-on-not-found`,
  `error.retry-after-not-retryable`, `error.field-unresolved`, `error.field-frame`, `error.field-not-object`), for a
  tool that answers no tree. A pointer the document lacks is not judged there when the error's reason is
  `INVALID_VALUE`, `CONSTRAINT`, `MISSING_ARGUMENT` or `UNKNOWN_ARGUMENT`, or its code is the tool's own, since only
  the declared arguments and constraints say which pointer a request may name (ATIP-0023 1.1).
- **`atip::mcp::instructions_problem` takes the instructions alone.** Its second parameter (the L2 clause that the
  first line names `skills.list` and `skills.get`) is the new `atip::mcp::instructions_guides_problem`, which the
  checker applies from L2.

## Checker atip-check 0.6.0 (2026-12-05)

The level of a rule is the level of the sentence it checks (D63). Built on the crate `atip` above. Eight rules change
level (five by D63; the unknown tool of MCP, `L0.effects` and `L1.idempotency` by D65), eight are split; the checker
has 95 rules, 7 more than 0.5.3. A rule that moves keeps its `kind` (the id without its level), and a rule split keeps
it in both halves. An L2 run judges what it judged, apart from the `list` rule above: every judgement that moves stays
at or below L2.

| 0.5.3 | 0.6.0 | What changes |
|---|---|---|
| `L0.unknown-argument` | `L1.unknown-argument` | moves; CLI |
| `L0.version` | `L1.version` | moves; CLI |
| `L0.version-format` | `L1.version-format` | moves; CLI, SHOULD |
| `L0.mcp-tools-list` | `L1.mcp-tools-list` | moves; MCP |
| `L0.mcp-unknown-tool` | `L1.mcp-unknown-tool` | moves; MCP |
| `L2.search` | `L1.search` | moves; SHOULD |
| `L2.effects` | `L0.effects` | moves; cites ATIP-0008 1.1 (the definition of `read`) and 2 |
| `L2.idempotency` | `L1.idempotency` | moves; it judges the class ATIP-0008 3.1 (L1) has an operation declare, so it follows that sentence to L1 |
| `L0.unknown-operation` | `L0.unknown-operation`, `L1.unknown-operation` | L0: the code, a non-empty `expected`, no `meta.operation`, no `field`, `meta.schemaVersion` `1.0`. L1: `expected` is the root entries of the tree |
| `L0.bare` | `L0.bare`, `L1.bare` | L0: `OPERATION_REQUIRED` and a non-empty `expected`. L1: `expected` is the root entries of the tree |
| `L0.http-method` | `L0.http-method`, `L1.http-method` | L0: `405` with `Allow`; `OPTIONS` is `204` with `Allow` and `Accept-Query` where the route takes `QUERY`. L1: the `Link` to `openapi.json`, `Accept-Query` on every response of a `QUERY` route, the `POST` to `openapi.json` |
| `L0.http-authentication` | `L0.http-authentication`, `L1.http-authentication` | L0: the `401` answers of the probe's route and of an unknown route. L1: the two `GET` of `openapi.json` |
| `L0.envelope` | `L0.envelope`, `L2.stream` | the lines of a stream are judged by `L2.stream`; below L2 a stream line is skipped |
| `L1.mcp-discover` | `L0.mcp-discover`, `L1.mcp-discover`, `L2.mcp-skills` | `server/discover` is answered at every level (ATIP-0012 2.3, 3.1). L0: a result of `resultType` `"complete"` with `supportedVersions`, `capabilities` and the caching hints. L1: the `tools` capability and the `instructions` pointer. L2: the clause that the first line of `instructions` names `skills.list` and `skills.get`, in `L2.mcp-skills` |
| `L1.answers` | `L0.answers`, `L1.answers` | L0: the lines that need the envelope and its request (`meta.operation-absent`, `meta.operation-on-authentication`, `meta.operation-on-not-found`, `error.retry-after-not-retryable`), judged without a catalog. L1: those that need it |
| `L1.error-field` | `L0.error-field`, `L1.error-field` | L0: `error.field-unresolved`, `error.field-frame`, `error.field-not-object`, judged without a catalog. L1: the pointers that need the declared arguments |

Citations that change with no change of level or of judgement:

| Rule | Cites |
|---|---|
| `L0.envelope` | ATIP-0001 1 |
| `L0.refusal-effects` | ATIP-0002 3.1 |
| `L0.unknown-operation` | ATIP-0002 4.1; ATIP-0001 1.5, 1.7; ATIP-0002 1.1 (`L1.unknown-operation`: ATIP-0018 1.2; ATIP-0033 1.1) |
| `L0.bare` | ATIP-0002 4.1 (`L1.bare`: ATIP-0018 1.2; ATIP-0033 1.1) |
| `L1.no-state` | ATIP-0022 2.1 |
| `L1.answers` | ATIP-0001 1.5; ATIP-0021 1.1, 2.1 (`L0.answers`: ATIP-0001 1.5; ATIP-0002 1.1) |
| `L1.error-field` | ATIP-0023 1.1; ATIP-0024 1.1 (`L0.error-field`: ATIP-0002 1.1) |
| `L1.output-data` | ATIP-0022 5.3 |
| `L1.mcp-discover` | ATIP-0040 3.1; ATIP-0012 3.1 (`L0.mcp-discover`: ATIP-0012 3.1) |
| `L2.mcp-skills` | ATIP-0053 1, 2.1; ATIP-0040 3.1 |
| `L2.mcp-tasks` | ATIP-0055 1.1, 2, 3.1 |
| `L2.stream` | ATIP-0045 1, 1.1; ATIP-0048 1; ATIP-0054 1.1 |
| `L0.http-content-type` | ATIP-0014 1.1; ATIP-0015 1.1; ATIP-0016 1 |
| `L0.http-method` | ATIP-0038 1 step 4 (`L1.http-method`: ATIP-0037 2.2, 2.3; ATIP-0052 1.2) |
| `L0.http-media-type`, `L0.http-query`, `L0.http-body`, `L0.http-order` | ATIP-0038 1 steps 6, 7, 10 and the order of 1 |
| `L0.http-authentication` | ATIP-0017 1.1, 2.1, 2.2; ATIP-0038 1 steps 1, 3 and 5; ATIP-0038 1.3 (`L1.http-authentication`: ATIP-0052 1.2) |
| `L0.mcp-result` | ATIP-0013 1, 2, 3.1 |
| `L1.mcp-unknown-tool` | ATIP-0040 1.2; ATIP-0013 3.1 |
| `L0.mcp-no-prompt` | ATIP-0012 1.1 |
| `L0.outcome` | ATIP-0001 1.2; ATIP-0002 1.3; ATIP-0011 1.1; ATIP-0014 3; ATIP-0013 3.1, 3.2 |
| `L0.mcp-revision` | ATIP-0012 1.1, 2.1, 2.2, 2.4 |
| `L1.http-openapi` | ATIP-0052 1.1, 1.2 |
| `L2.destructive-preview`, `L2.dry-run` | no longer cite ATIP-0008 2, a sentence of level L0 |
| `L0.effects` | ATIP-0008 1.1, 2 |
| `L1.idempotency` | ATIP-0008 3.1 |

- **The size bound of an L0 HTTP server.** `L0.http-too-large` read `input.maxBytes` of an operation document, which only an
  L1 tool answers, so an L0 server with no tree stayed `unprovided`. The fixture's `serve.http` entry takes `maxBytes`,
  the bound of the probe's operation in bytes, and the rule reads it where the tool answers no operation document
  (ATIP-0019 6.1). With neither the rule is `unprovided` as before.
- **`L0.answers` and `L0.error-field` judge a tool that answers no tree.** The function returned when the run had no
  catalog, so an L0 tool was never judged on them. A tool whose answers lack `meta.operation` after the operation
  resolved, or whose `error.field` does not resolve in the request, now fails them at L0.
- **`L1.catalog` refuses a `list` with no `cursor`** through the crate's new `cat.list-without-paging` (ATIP-0028 1.1).
- **What a claim at each level now judges.** Rules a run at L0 no longer runs: an unknown option is refused,
  `--version`, `tools/list` equal to the derivation, `expected` equal to the tree, the `Link` to `openapi.json`,
  `Accept-Query` on every response of a `QUERY` route, `openapi.json` under a credential, the lines of a stream.
  Rules it newly runs: `L0.mcp-discover` (MCP), `L0.answers`, `L0.error-field`, and `L0.effects` (the text flags
  `--help` and `--version`; its reads need a tree, so a tool without one gets `unsupported` for them). An L1 run newly
  runs `L1.idempotency` with `--deep`, a MUST that can fail (it was `L2.idempotency`; it needs a tree), and `L1.search`,
  a SHOULD that is an advisory and never a failure. An L2 run judges what it judged.

## Crate atip 0.4.2 (2026-12-04)

- **A batch item's `data` may follow any of the operation's single outputs.** `batch.item-data` checked every item
  against the first output that is not the batch output; an operation that answers a written item and a dry run with
  different reports (a manifest and a preview) failed for its dry-run items. An item now passes when its `data`
  follows one of the operation's single outputs, and the message names each one when none fits (ATIP-0047 2.2; issue
  #88).
- **A preview's commit step on a last page is no next-page step.** `page.cursor-step-without-next-cursor` counted every
  step with a `cursor`; the commit step of a paged preview repeats the preview's arguments (ATIP-0041 1.1), its
  `cursor` among them, so a last page with no `nextCursor` failed. Steps with `commit: true` are not counted (issue
  #88).

## Checker atip-check 0.5.3 (2026-12-04)

Built on the crate `atip` 0.4.2: the `batch.item-data` and commit-step changes above reach `L2.batch` and `L1.paging`.

- **`L1.fields` reads `keep` from the output the answer names.** It took `keep` and `records` from the first output
  that selects fields; an operation whose dry run answers another report with its own `keep` failed although
  `meta.fields` held exactly the selection and that output's `keep`. The check now uses the output `meta.output` names,
  and the first output that selects fields when the answer names none or an output the operation does not declare
  (ATIP-0030; issue #88).
- **`L2.batch` sends one `ok` request as its all-`ok` batch.** It sent the fixture's first `ok` request twice in one
  batch and required both items written or unchanged; a create answers the second copy with its own conflict, so a
  correct tool failed. The batch now holds the request once; batches of several items come from the refused case and
  the fixture's `batchFailsAt`, so a tool whose fixture lists no `batchFailsAt` is no longer checked with a batch of
  several written items (ATIP-0047 2; found by canon's deep run).
- **A clock reading no longer fails `L1.flag-form` or the joined-and-separate form check.** Both learn which members
  change from run to run by sending the reference form twice, and sent both before the compared form; when the two
  runs fell in the same second, a timestamp written a second later by the compared form counted as a difference. The
  reference form now runs again after the compared forms (ATIP-0034 1.1; found by canon's deep run).

## Checker atip-check 0.5.2 (2026-12-04)

Built on the crate `atip` 0.4.1.

- **`L1.paging` no longer fails a tool for accepting its own default.** To test that a cursor is bound to its arguments
  the checker sends the next-page step with one argument changed. For an enum left out of the step it chose the first
  possible value, which is the same request when that value is the argument's `default`; a tool that binds its cursor to
  the arguments with defaults filled in answered the page and failed the check. The checker now changes an enum only to
  a value other than the one it has, given or by default (ATIP-0028 1.2; issue #80).
- **`L2.guide-commands` reads a guide line as the shell does.** A fenced command line is split into words by the shell's
  quoting, so `--title "Add login"` and `--input '[{…}]'` are one argument each; a line ending in `\` continues on the
  next. A line with an unquoted pipe, redirect, `;`, `&`, backquote or `$(`, or an unterminated quote, is not judged
  and is named in a note; unquoted `<lowercase>` text reads as a redirect, so its line is not judged either. Before, a
  line was split at every space, and any line holding `>`, which every `<PLACEHOLDER>` does, was skipped: such lines
  are judged now, and a guide line with a placeholder that does not parse fails where it passed. A fenced JSON object
  with neither `operation` nor `arguments` (a sample answer, a manifest) is no invocation and is not judged; a step may
  carry `x-` members, as `schema/step.schema.json` admits (ATIP-0046 1.2, ATIP-0021 1.1; issue #85).

## Checker atip-check 0.5.1 (2026-12-03)

Built on the crate `atip` 0.4.1.

- **`id` and `parent` may hold `:` and `@`.** The checker accepts the ids `sha256:<hex>` and `name@1.0` on the three
  bindings and refuses `/`, `#`, a space and `%` as before ([D64](decisions/D64-id-admits-colon-and-at.md); ATIP-0018
  1.4). On HTTP it expects `Location` of a created item with the `id` as written, not as `%3A` and `%40`.
- **An operation's own definition of a shared argument is no longer refused.** 0.5.0 refused every operation that gave the
  argument object of a shared argument. Now an operation that defines it in full (ATIP-0019 5.1) may change `required`,
  `default`, the `cli` member except `cli.valueName`, the wording of `help`, and an enum to a subset of the shared one; it
  passes `cat.argument-shared-and-full`, which refuses it only when the same operation also names the argument by a string
  (ATIP-0022 7 rule 15). What it may not change is checked, which 0.5.0 never saw, by `cat.argument-type-differs` with
  the member named in the message: the value type, `repeatable`, the `domain`, `cli.valueName` (the same name with another
  value name is another meaning; an absent one is the name in `UPPER_SNAKE_CASE`) and an enum that lists a value the shared enum does not (ATIP-0027 1.3). A catalog
  that changed one of these in an operation's own definition of a shared argument, which 0.5.0 refused anyway, is still
  refused, now for that member.

## Crate atip 0.4.1 (2026-12-03)

- **`id` and `parent` may hold `:` and `@`** ([D64](decisions/D64-id-admits-colon-and-at.md); ATIP-0018 1.4,
  ATIP-0037 3). `ID_PATTERN` is `^[A-Za-z0-9._~:@-]+$`, so the `Input` schema, the checks of input documents and the
  rendering of a step accept an `id` such as `sha256:<hex>` or `name@1.0`; the refused values are as before (`/`, `#`, a
  space, `%`, `.` and `..`). A step renders such an `id` into an HTTP path as it is written (`step::encode_segment`
  leaves `:` and `@`), and so does the `Location` of a created item. `step::matches_id_pattern` is the pattern as a
  function, the one place the crate states the character set.
- **A shared argument may be defined in full by an operation** (ATIP-0019 5.1). `atip::check` no longer refuses an
  operation whose own argument object carries the name of a shared argument, if the operation does not also name it by a
  string and keeps the value type, `repeatable`, `domain` and `cli.valueName` of the shared argument (an enum keeps a
  subset of its values); `required`, `default`, the rest of `cli` and the wording of `help` may change.

## TypeScript 0.3.1 (2026-12-03)

- **`id` and `parent` may hold `:` and `@`** ([D64](decisions/D64-id-admits-colon-and-at.md); ATIP-0018 1.4,
  ATIP-0037 3). `ID_PATTERN` is `^[A-Za-z0-9._~:@-]+$`: a tool accepts `sha256:<hex>` and `name@1.0` as the `id` of an
  item, and publishes the pattern in `Input` and in the OpenAPI document. `renderHttpStep` and the `Location` of `201`
  write `:` and `@` of a path segment as they are (`encodeSegment`).
- **Nothing else changes for a tool author.** An operation that declares its own argument under the name of a shared
  one, without `sharedArgument`, has always defined it in full; the checker (`scripts/check.ts`, `atip check`) no longer
  refuses that catalog.

## `atip/2`: one declaration folded into three surfaces (2026-12-03)

`atip/2` (contract id `atip/2`, minor `2.0`) declares each operation once as `[collection "."] verb` with one JSON input
document and folds that declaration mechanically onto the command line, HTTP and MCP
([D53](decisions/D53-standards-first.md), [D54](decisions/D54-one-declaration-three-surfaces.md); rationale in
[`proposals/standards-alignment.md`](proposals/standards-alignment.md)). The published JSON Schemas (`schema/`) use the
`$id` base `https://atip.chorok.dev/2/` ([D55](decisions/D55-atip-chorok-dev.md)).

- **55 numbered specifications.** The protocol is written as `ATIP-0001` to `ATIP-0055`, one protocol to a number
  (`spec/INDEX.md`), under the grammar of `spec/ATIP-0000.md` ([D57](decisions/D57-numbered-specifications.md),
  [D58](decisions/D58-spec-split.md)). Each has its own status, revision, dependencies and registries
  (`spec/PARAMETERS.md`, `spec/registries/`); `spec/core.md` and the three binding documents they were divided from now
  name, section by section, where each rule went; three tables have not moved (the conformance levels, `spec/core.md`
  3.2, and accepted work and framing failures on the command line, `spec/binding-cli.md` 6.2 and 6.4). The division
  changed no rule. The bullets below cite the numbered
  specifications.
- **Status and versions.** Every specification is `draft`, and the packages are released in that state
  ([D61](decisions/D61-release-as-draft.md)). A minor of `atip/2` is a fixed list of specification revisions
  ([D60](decisions/D60-minor-is-a-list-of-revisions.md)); the list of `2.0` is open (`spec/MINORS.md`) and closes when
  the specifications are `candidate`. A contract version is `MAJOR.MINOR`, with no patch number
  ([D62](decisions/D62-no-patch-number.md)); a tool declares `meta.contractVersion` `"2.0"`.

- **Operation ids and collections (ATIP-0018 1, ATIP-0022 3.1, 4.1).** An operation id is `{collection}.{verb}`
  (`members.list`, `members.get`, `plan-items.create`) or a bare root `verb` (`schema`, `lint`, `build`), each word
  kebab-case and the whole id at most 64 characters. A collection is a plural kebab-case noun declared in
  `tree.collections` and in its own `collection` document (`schema` with `{"collection": "<name>"}`), optionally with
  one `parent` collection (one level of nesting) or `singleton: true` (a singular noun whose operations take no `id`).
  The names `schema` (the root self-description operation) and `skills` (the guide collection, with `skills.list` and
  `skills.get`) are reserved; collision rules R1 to R5 keep every path and command word unambiguous across bindings. A
  request that names a collection without a verb (or no operation) is refused with `OPERATION_REQUIRED` (`meta.operation`
  set to the collection name, omitted at the bare root) and `expected` listing that collection's operation ids in tree
  order; an unknown operation or collection is `OPERATION_NOT_FOUND` with `expected` listing the operation ids of the
  known collection prefix, or the root operation ids and collection names.
- **The five standard verbs and actions (ATIP-0018 1.5, ATIP-0028 1.1).** On a collection, the five standard verbs have
  fixed meanings, effects, scopes and output shapes: `list` (`read`, on the collection; returns `data: {"items": [...]}`
  with `meta.page`), `get` (`read`, on an item by `id` or on a singleton; returns the item), `create` (`write`, on the
  collection; returns the created item with `id`), `update` (`write` or `destructive`, on an item by `id` or on a
  singleton; returns the updated item or preview/commit report), and `delete` (`write` or `destructive`, never
  `appends`, on an item by `id`, taking no arguments other than `id`, `parent`, `commit`, `planDigest` and
  `idempotencyKey`; returns the deletion report). Any other verb on a collection is a custom action and declares
  `on: "collection"` or `on: "item"` in the tree and in its operation document.
- **Reserved arguments (`id`, `parent`, `where`, `sort`, `include`) and the query profile (ATIP-0018 1.4, ATIP-0019 4,
  ATIP-0031 1.1, ATIP-0032 1.1).** Argument names are lower camelCase and never end in `Id`. `id` and `parent` match
  `^[A-Za-z0-9._~-]+$`, are neither `"."` nor `".."`, and never equal the verb of an `on: "collection"` action on their
  collection (R2); violations are refused on every binding with `INPUT_INVALID`, reason `INVALID_VALUE`, at `"/id"` or
  `"/parent"`. A collection may declare a `query` registry (`defaultSort`, queryable `fields` with their allowed
  operators and `sortable` flag, `relations` with `collection`, `many`, `fields` and `filterable`, and `limits`:
  `depth`, `conditions`, `listItems`, `maxLimit`). On a `read` operation of that collection, `where` takes a
  Mongo-style filter object (`$eq`, `$ne`, `$gt`, `$gte`, `$lt`, `$lte`, `$in`, `$nin`, `$contains`, `$startsWith`,
  `$exists`, `$and`, `$or`, `$not`, or a CEL string on a field with `domain.format: "cel"`), `sort` takes repeatable
  field paths (`-field` for descending), and `include` embeds declared relations (with per-relation `fields`, `where`,
  `sort` and `limit`). The `schemas` answer derives the layered `Where` and `Include` JSON Schemas and caps
  `limit.maximum` at `query.limits.maxLimit`. Step 2 of `ATIP-0024 1.1` checks input documents in a fixed order: (a)
  `query.limits` (`INPUT_TOO_LARGE`, reason `TOO_COMPLEX`), (b) `id` and `parent`, (c) the query profile
  (`UNKNOWN_FIELD`, `OPERATOR_NOT_ALLOWED`, `SORT_NOT_ALLOWED`, `RELATION_NOT_ALLOWED`, `INVALID_VALUE`), (d)
  `maxLimit`, and (e) the `Input` schema (`MISSING_ARGUMENT`, `UNKNOWN_ARGUMENT`, `INVALID_VALUE`).
- **Sixteen conditions, `LIMITED`, `error.retryAfter` and `verdict` (ATIP-0002 1, 2, 5).** The condition
  vocabulary adds `LIMITED` (`refused: true`, `retryable: true`; recommended code `RATE_LIMITED`) for a request rate,
  quota or concurrency allowance that refills with time, distinct from `UNAVAILABLE` (a dependency that is down,
  overloaded or in maintenance). When `error.retryable` is `true`, `error` may carry `retryAfter` (non-negative integer
  seconds), mirrored in the HTTP `Retry-After` header. A `FAILED` code in the error registry may declare `verdict: true`
  when it reports a negative domain verdict of an operation that ran to completion (`LINT_FAILED`); `UNVERIFIABLE` is a
  verdict by definition. On `UNKNOWN_ARGUMENT` and `MISSING_ARGUMENT`, `error.expected` lists every declared argument
  name of the operation.
- **Idempotency, `meta.context` and unknown outcomes (ATIP-0001 1.6, ATIP-0008 3, ATIP-0043 1).** Every `write` and `destructive`
  operation declares `idempotency` (`replay-safe`, `content-keyed`, `appends`, `once`; `delete` is never `appends`). An
  `idempotencyKey` (`^[!-~]{1,255}$`) is scoped to `[tool, operation, meta.context, caller, idempotencyKey]` and bound
  to the normalised argument payload without `idempotencyKey`; a repeat with the same payload replays the first answer,
  and a repeat with a different payload is refused with `IDEMPOTENCY_KEY_CONFLICT` at `"/idempotencyKey"`. When the
  first request's outcome is unknown, the tool reconciles with the system that holds the effect: an operation that
  takes `idempotencyKey` and is not `replay-safe` registers a `REQUIRED` code of its own (such as
  `RECONCILIATION_REQUIRED`) and refuses an unreconciled repeat with an inspection step in `hint` or `meta.next`,
  keeping the key reserved; a `replay-safe` operation may run the work again under the reserved key.
- **HTTP binding: resource routes, `QUERY`, RFC 9457 problem details and OpenAPI 3.2.1 (ATIP-0014 to ATIP-0017, ATIP-0037, ATIP-0038, ATIP-0049 to ATIP-0052).**
  Every operation folds into a route under `{base}/{surface}` (`tree.surface`, such as `"v1"`): `GET`, `HEAD` and
  `QUERY` (RFC 10008) on `/{surface}/c` for `c.list` and on `/{surface}/c/{id}` for `c.get`; `POST /{surface}/c` for
  `c.create`; `PATCH /{surface}/c/{id}` for `c.update`; `DELETE /{surface}/c/{id}` for `c.delete`; `/{surface}/c/{verb}`
  or `/{surface}/c/{id}/{verb}` for custom actions (`GET`/`HEAD`/`QUERY` for `read`, `POST` for `write` and
  `destructive`); `/{surface}/p/{parent}/c...` for a child collection; and `/{surface}/s` for a singleton. A `read`
  request without body arguments uses `GET` (or `QUERY` with `{}` or an empty body); a `read` request with `where`,
  `sort`, `include` or other body arguments uses `QUERY` with a JSON body, and every response on a route that takes
  `QUERY` carries `Accept-Query: application/json`. `OPTIONS` answers `204 No Content` with `Allow`, `Accept-Query` and
  `Link: <{base}/{surface}/openapi.json>; rel="service-desc"`. On HTTP, `id` and `parent` travel in the path, the six
  control arguments (`commit`, `planDigest`, `limit`, `cursor`, `all`, `fields`) in the URL query string,
  `idempotencyKey` in the `Idempotency-Key` header as an RFC 9651 Structured Field String, and all other arguments in
  the JSON body. Success responses carry the envelope as `application/json` with `200 OK` (including destructive
  previews and dry runs), `201 Created` with `Location` on a non-dry-run `create`, or `202 Accepted` with `Location` on
  an `async` start whose monitor renders to a `GET`, and `Link: rel="next"` on a paged `GET`. Failure responses carry
  `Content-Type: application/problem+json` (RFC 9457 `type` `{base}/{surface}/schema/errors/<CODE>`, `title`, `status`,
  `detail` with the failure envelope's `ok`, `error`, `data?` and `meta` as extension members) and map deterministically
  to HTTP statuses (ATIP-0014 Table T3: `400` for framing `INPUT_INVALID`, `OPERATION_REQUIRED` and `REQUIRED`, `401` with
  `WWW-Authenticate` for `AUTHENTICATION_REQUIRED`, `403` for `DENIED`, `404` for `NOT_FOUND`, `405` with `Allow`,
  `409` for `EXISTS`, `CONFLICT`, `STALE` and non-`/id` `EXPIRED`, `410` for `EXPIRED` on `/id`, `413` with
  `Connection: close` for `TOO_LARGE`, `415` with `Accept-Query` or `Accept`, `422` for argument/query `INVALID`,
  `verdict: true` `FAILED` codes and `UNVERIFIABLE`, `429` with `Retry-After` for `LIMITED`, `500` for `CORRUPT`,
  non-verdict `FAILED`, `INCOMPLETE` and `INTERNAL`, `501` for `UNSUPPORTED`, `503` with `Retry-After` for
  `UNAVAILABLE`, `504` for `TIMEOUT`). Discovery answers (`schema`, `skills.list`, `skills.get`,
  `/{surface}/openapi.json`, `/{surface}/schema/errors/{CODE}`, `/.well-known/api-catalog`) carry `Cache-Control` with
  `max-age` and an `ETag` (answering `304 Not Modified` on `If-None-Match`); every other answer carries
  `Cache-Control: no-store`. `GET {base}/{surface}/openapi.json` serves the mechanically derived OpenAPI 3.2.1 document.
- **MCP binding: MCP `2026-07-28` alone, three umbrella tools, Tasks and Skills (ATIP-0012, ATIP-0013, ATIP-0039, ATIP-0040, ATIP-0053 to ATIP-0055).** The binding
  speaks MCP `2026-07-28` and no other revision ([D52](decisions/D52-mcp-latest-revision.md)): there is no `initialize`
  handshake, every request carries `io.modelcontextprotocol/protocolVersion` and
  `io.modelcontextprotocol/clientCapabilities` in `params._meta` (`-32602` without them or on `initialize`; `-32022`
  with `{supported: ["2026-07-28"], requested}` for another version), and `server/discover` describes the server
  (`resultType: "complete"`, `cacheScope: "public"`, `ttlMs`, `serverInfo` in `_meta`, and `instructions` naming `read`
  with `{"operation":"schema"}` and, at L2, `{"operation":"skills.list"}` and `{"operation":"skills.get"}`).
  `tools/list` is the umbrella tools `read`, `write` and `destructive` that have an operation
  ([D50](decisions/D50-mcp-umbrella-tools.md), [D56](decisions/D56-mcp-operation-enum.md)), with `cacheScope:
  "public"`, an `enum` of the tool's operation ids and `x-mcp-header: "Operation"` on `inputSchema.properties.operation`,
  and effect annotations; an operation called through another
  effect's tool is refused with `INPUT_INVALID`, reason `WRONG_TOOL`, at `"/operation"`. At L2, when an operation
  declares `async` (`meta.work` carries `{id, state, createdAt, updatedAt}`), the server declares the MCP Tasks
  extension (`io.modelcontextprotocol/tasks`): a client declaring that capability receives a `CreateTaskResult`
  (`resultType: "task"`, `taskId: meta.work.id`, `status: "working"`) and polls with `tasks/get` (or cancels with
  `tasks/cancel`; `subscriptions/listen` acknowledges and closes gracefully), while a client without it uses the monitor
  operation through `read`. At L2, the guides of `skills.list` and `skills.get` are also served through the MCP Skills
  extension (`io.modelcontextprotocol/skills`: `skills/list`, `skills/get`) and `resources` (`resources/list`,
  `resources/templates/list`, `resources/read` serving `skill://<id>/SKILL.md` and optional `references/full.md`).

## Removal of `atip/1` from main (2026-12-03)

`atip/2` is the repository's only protocol. `atip/1` is kept at the tag `v1.6.2` (spec 1.6.2) and in the published crate
`atip` 0.3, checker `atip-check` 0.4 and TypeScript package `@journeykit/atip` 0.1; a tool on `atip/1` stays on those.

- **MCP tools name their operations (ATIP-0040 4.1).** In `tools/list`, `operation` of `read`, `write` and
  `destructive` is an `enum` of the operation ids of that tool, in the catalog's order, so a client or model host
  catches a wrong id before the call; a tool with no operation is not listed, and `ttlMs` is the deployment's choice
  ([D56](decisions/D56-mcp-operation-enum.md)). `atip-check` checks the list against the catalog (`L0.mcp-tools-list`),
  and `tool.toolsList()` of `@journeykit/atip` and `atip::mcp::tools_list` follow the catalog.
- **Removed.** `spec/atip-1.md` and the `atip/1` annexes `spec/annex-fields.md`, `annex-domains.md` and
  `annex-schema.md`; the `atip/1` JSON Schemas in `schema/`; every `atip/1` example under `examples/` and its
  `invalid/` directory; `scripts/check.ts` and `scripts/wire-1.ts`, the checker and the wire shapes of `atip/1`; and the
  `atip/1`-only guides `approaches/implementation.md` and `approaches/migration.md`.
- **Moved up one level.** `spec/2/*` to `spec/` (`core.md`, `binding-cli.md`, `binding-http.md`, `binding-mcp.md`,
  `annex-fields.md`, `annex-domains.md`, `annex-design.md`, plus `annex-query.md`), `schema/2/*` to `schema/` (under
  `https://atip.chorok.dev/2/`), `examples/2/*` to `examples/` and `scripts/check-2.ts` to `scripts/check.ts`. The
  crate's embedded copy of the schemas stays in `crates/atip/schema/`, kept byte-identical to `schema/`.
- **Kept.** `examples/plan-digest/`, the plan digest test vectors that `scripts/plan-digest.ts` and the crate's test
  `plan_digest_vectors` run; `proposals/` and `decisions/` as history.

## Checker atip-check 0.5.0 (2026-12-03)

`atip check` checks `atip/2` tools, and nothing of `atip/1`: a tool still on `atip/1` stays on `atip-check` 0.4. The
checker builds on the workspace crate `atip` 0.4 with its feature `validate` and reuses `atip::check` for the rules of
catalogs, envelopes, streams and input documents. `approaches/checker.md` describes it.

- **Rules cite the numbered specifications.** Each rule a report names carries the sections it judges as
  `ATIP-NNNN <section>` (`ATIP-0037 2.1`), the form `spec/INDEX.md` resolves. Three rules also cite a table that has
  not moved, as `cli 6.2` or `cli 6.4` (`spec/binding-cli.md`): `L0.unknown-argument`, `L1.input-framing` and `L2.work`.
- **Drivers.** The checks send requests `{operation, arguments}` to a driver and read answers: the JSON documents, the
  measured changes and the transport facts. The CLI driver renders a request by ATIP-0034 Table T9 as argv. The HTTP driver
  (`--binding http`) starts the tool as a server once per sequence in that sequence's copy of the fixture state, renders
  each request from the catalog onto its route and method under `{base}/{surface}` (`GET`, `QUERY`, `POST`, `PATCH` or
  `DELETE`, with `id` and `parent` in the path, control arguments in the query string, `idempotencyKey` in
  `Idempotency-Key`, the remaining arguments as the JSON body, and the fixture's credential headers), reads the status,
  the headers and the body (stripping the RFC 9457 top-level problem members on `4xx`/`5xx`, or reading an event stream
  event by event), and stops the server with its process group. The MCP driver (`--binding mcp`) starts the tool as an
  MCP server over stdio once per sequence and speaks MCP `2026-07-28` alone (no handshake; protocol version, client
  capabilities and client info in `_meta`; ready once it answers `server/discover`), sends a `tools/call` of the
  umbrella tool of the operation's effect with `{operation, arguments}` (and exercises the Tasks and Skills extension
  methods at L2), reads the result, the notifications and any request the server sent (answered at once with `-32601`),
  and stops the server with its process group.
- **Command line.** `--contract` is gone (`atip/2` has one minor, `2.0`); `--binding` names the driver (`cli`, the
  default, `http` or `mcp`), or two different ones, comma-separated, for the parity checks of the pair. `--level`,
  `--deep`, `--jobs` and `--json` are unchanged. The report names its `binding` (`cli+mcp` for parity), the summary
  line reads `ATIP 2.0 HTTP L2 …` on HTTP and `ATIP 2.0 CLI+MCP L2 parity …` for parity, an HTTP finding names
  `METHOD target -> status` in `http` and an MCP finding `tools/call <tool> {arguments} -> …` in `mcp`.
- **Fixture.** Every request is an invocation `{operation, arguments}`: `setup`, `probe` and the entries under
  `operations.<id>` (`ok`, `missingValue`, `paged`, `fields`, `domainRejects`, `preview`, `allowedEffects`,
  `batchFailsAt`, `async`). `contractVersion`, `commands`, `globalOptions` and argv arrays are gone. A fixture of 0.4
  is refused with `FIXTURE_INVALID`, reason `WRONG_SHAPE`. `serve.http` tells the HTTP driver how to start the
  server: `argv`, `env`, `url` (with `{port}` for a free port the checker picks; without it the first `http://` URL the
  server prints on stdout), `surface` (the surface version segment under the base, default `v1`), `ready` (the path
  whose `GET` answers once it listens, default `/{surface}/openapi.json`), `credentials` (the headers of a valid
  credential) and `open` (the operations that answer without a caller). `serve.mcp` tells the MCP driver: `argv` and
  `env`.
- **Checks.** 88 checks, one per pass condition (`approaches/checker.md` §6): the envelope, outcome and registry at L0;
  the catalog, collections (`L1.collections`, except on HTTP where the method is the verb), the input checks, steps,
  paging and fields at L1; the destructive exchange, dry run, idempotency and keys, accepted work, streams, batches and
  the guides (`L2.skills` on `skills.list` and `skills.get`, `L2.guide-commands`) at L2; the CLI's argv grammar, JSON
  mode, stdout and stderr, terminal and environment runs, the help line (`schema --json`, `skills list`,
  `skills get <ID>`) and `--input` framing; HTTP's statuses of ATIP-0014 Table T3 (`201` with `Location` on `create`, `422`,
  `429`, `410`), `application/json` and RFC 9457 `application/problem+json` with `Cache-Control` and `ETag`
  (`L0.http-content-type`), each step of ATIP-0038 Table T10 (`405` with `Allow`, `204` on `OPTIONS` with `Allow`, `Accept-Query`
  and `Link: rel="service-desc"`, `415` with `Accept-Query`/`Accept`, `400` on `GET` with a body or an unknown query
  parameter, `401` with `WWW-Authenticate` for an invalid or missing credential, `413` with `Connection: close` on
  `Content-Length` before the body and on a chunked body, `NOT_JSON` and `NOT_OBJECT`) and its order with two faults in
  one request (`L0.http-order`), `QUERY /{surface}/schema` with an empty or `charset` body (`L1.http-request`),
  `GET` and `HEAD` of `/{surface}/openapi.json` equal to `atip::catalog::Catalog::openapi` (`L1.http-openapi`), `202`
  with `Location` for accepted work (`L2.http-accepted`), and the framing of an event stream (`L2.http-sse`); MCP's
  `tools/list` (`L0.mcp-tools-list`), the tool result (`L0.mcp-result`), `-32602` for an unknown tool
  (`L0.mcp-unknown-tool`), no server request during a call (`L0.mcp-no-prompt`), `-32022` for another revision and
  `-32602` for `initialize` (`L0.mcp-revision`), `server/discover` and its `instructions` line (`L1.mcp-discover`), the
  resolution order with `WRONG_TOOL` (`L1.mcp-resolution`), progress notifications (`L2.mcp-progress`), the Tasks
  extension (`L2.mcp-tasks`), and the Skills extension (`L2.mcp-skills`); and parity across two bindings
  (`L1.parity-catalog`, `L1.parity-answers`).
- **`atip` itself.** `atip` is an ATIP 2.0 CLI L2 tool: its operations are `check`, `schema`, `skills.list` (`atip
  skills list`) and `skills.get` (`atip skills get <ID>`), with the collection `skills`, every operation takes
  `--input`, and its refusals are the core codes (`INPUT_INVALID` with a reason, `OPERATION_NOT_FOUND`,
  `OPERATION_REQUIRED`, `SKILL_NOT_FOUND`). CI checks the claim with
  `atip check --bin atip --fixture crates/atip-check/tests/self/atip.fixture.json --level L2 --deep`.

## Crate atip 0.4.0 (2026-12-03)

The crate speaks `atip/2` (`spec/`, contract `atip/2`, minor `2.0`) on the CLI, HTTP and MCP bindings, and nothing of
`atip/1`: a tool still on `atip/1` stays on `atip = "0.3"`, and `atip-check` 0.5 builds on this version. Everything a
tool calls changes; the table maps the 0.3 pieces to their 0.4 ones.

| 0.3 (`atip/1`) | 0.4 (`atip/2`) |
|---|---|
| `CliError`, `ErrorBody`, `field` an argv name or a pointer, `hint` a string | `Error` (`Error::new(&row, msg)`, `Error::core(code, msg)`) with `refused`, `retryAfter`, `field` a JSON Pointer (`.argument(name)`), `hint` a `Hint` (`{text?, operation?, arguments?, missing?}`); it serializes as the error object |
| `CodeInfo { exit, … }`, `EXIT_FAILED`, `EXIT_REFUSED`, `reserved_code`, `Minor` | `CodeInfo { refused, retryable, verdict, … }` (`CodeInfo::of`, `of_retryable`, `of_verdict`, `core`), `condition::{Condition, CORE_CODES, condition_of, is_refusal, registration_problem}` (sixteen conditions, `Limited` included); `outcome::{Outcome, failure_status, code_statuses}` gives the exit, the HTTP status of ATIP-0014 Table T3 and MCP's `isError` |
| `meta.command`, `next` `{command, argv}`, `shell::{quote, split_argv}` | `Meta` with `operation`, `work` (`createdAt`, `updatedAt`), `context`, `next: Vec<Step>`; `Envelope`, `StreamLine`; `Step::{to_argv, to_http, to_mcp}` render a step on each binding (ATIP-0034 Table T9, ATIP-0037 Table T9, ATIP-0040 Table T9) |
| `describe::Described`, `project`, `doc::CommandDoc`, `fragment` | `project::{Table, Collection, Op, ArgRow}` + `Table::project(&clap::Command)` → `Projection` (typed `doc` documents and a `Catalog`); the crate supplies `schema`, `skills list` (`skills.list`) and `skills get` (`skills.get`) |
| `fields::Declared::select(Option<&str>)` | `fields` takes the `fields` argument as an array and projects both top-level records and included relations (ATIP-0029 and ATIP-0030, ATIP-0032 2); `--fields` and `--sort` split outside bracketed keys |
| `cursor::Cursors`, `next_page_argv` | `cursor::{issue, resume, next_page}` bound to the operation, its arguments, `meta.context` and the caller |
| `plan::{commit_next, preview_next, STOPPED_MIDWAY}` | `plan::{commit_step, preview_step, gate, stopped_part_way}`; a stop part-way is the tool's `<SUBJECT>_INCOMPLETE` with the refused code as `reason` |
| `help::refuse_help` with a `schema …` hint string | `help::{refuse_help, refuse_version, resolve, require_operation}`, the hint a step on `schema` |
| — | `input::{read, document}` and `query`: `--input` framing, the argv document, the merge (`INPUT_CONFLICT`), env and default fill, and validation in the five classes of ATIP-0024 1.1 step 2 (`query.limits`, `id`/`parent`, the query profile, `maxLimit`, `Input`) and constraints without a JSON Schema validator |
| — | `idempotency::{Store, MemoryStore}`: key scope (`[tool, operation, context, caller, key]`), payload fingerprint, atomic reservation and replay |
| — | `http` and `mcp`: server-free HTTP route folding, ATIP-0038 Table T10 request framing, input reassembly, RFC 9457 problem details and discovery; MCP `2026-07-28` umbrella tools, `server/discover`, and the Tasks and Skills extensions |
| `schema::envelope_problems` and the other `*_problems` | `schema::{problems, def_problems, compile}` over `schema/` (feature `validate`) and `check`, the rules of `scripts/check.ts` |

- **Operations, collections and words.** `id` splits and joins `[collection.]verb` operation ids, recognises the five
  standard verbs (`list`, `get`, `create`, `update`, `delete`), and converts argument names to CLI flags
  (`forAgent` ↔ `--for-agent`); `id::clap_argument_name` is the one naming rule the projection and the argv reading
  share.
- **The catalog.** `project::Table` holds what clap does not say (collections with `parent`, `singleton`, `item` and
  `query`, and per operation its effect, `on` scope, idempotency, monitor, errors, outputs and their schemas, examples,
  validators and `rejects`, domains); `Table::project` reads the clap tree for the rest (`[collection.]verb` ids,
  `valueType` from the value parser, `required`, `repeatable`, typed defaults, the `cli` member, the constraints clap
  states) and refuses a shape it cannot express. `catalog::Catalog` holds the `schema` answers and derives the full
  argument set, `Input` and the layered `Where` and `Include` query schemas (`derive_input`), each binding's catalog
  (`Catalog::project`: no `cli`, no batch, no `path` operation without a shared file system), every `schema` answer
  (`schema_answer`), the folded HTTP routes and methods, and the OpenAPI 3.2.1 document of HTTP (`openapi`).
- **HTTP and MCP.** `http` resolves routes under `{base}/{surface}`, frames requests in the order of ATIP-0038 Table T10
  (`frame`), assembles path, query, `Idempotency-Key` and body arguments into one input document (`Call::assemble`),
  and frames responses (`respond`, `discovery`, `sse_event`) with ATIP-0014 Table T3 statuses, `Cache-Control`, `ETag`,
  `Location`, `Retry-After` and RFC 9457 `application/problem+json` failure bodies. `mcp` speaks MCP `2026-07-28` alone
  (`REVISION`, `protocol_error`, `discover_result`, `tools_list_result`, `resolve`, `wrong_tool`) and provides the
  Skills extension (`Skills`) and the Tasks extension (`find_task`, `task_result`, `subscription_acknowledged`,
  `subscription_closed`).
- **Validation.** With the feature `validate`, `schema` validates against the embedded copy of `schema/` (the test
  `schema_copy` keeps it byte-identical) and `check` applies the rules a schema cannot state to catalogs, envelopes,
  streams, input documents and recorded exchanges of the three bindings.

## TypeScript 0.3.0 (2026-12-03)

`@journeykit/atip` speaks `atip/2` (contract version `2.0`, `spec/`) and no longer `atip/1`; a tool that stays on
`atip/1` stays on 0.1 (0.2.0 was never published). You declare collections with `defineCollection` and operations
(`[collection "."] verb`) with
`defineOperation`: the package derives the catalog, the registries, each operation's `Input` and layered query schemas,
and the OpenAPI 3.2.1 document from those declarations, answers every request through one transport-free core, and
serves that core on the CLI (`runCli`), HTTP (`fetchHandler`) and MCP (`mcpHandler`: MCP `2026-07-28` alone, with three
umbrella tools named by effect, `read`, `write` and `destructive`, plus the Tasks and Skills extensions).
`renderCliStep`, `renderHttpStep` and `renderMcpStep` render a step into a request of each binding.

- **`defineCollection` and `defineOperation` replace `defineCommand`.** `defineCollection({ collection, summary,
  parent?, singleton?, item?, query? })` declares a collection and its optional query registry (ATIP-0031 and ATIP-0032: `defaultSort`,
  `fields`, `relations`, `limits`). `defineOperation` declares an operation with id `[collection "."] verb`
  (`members.get`, `members.tag`, `lint`), enforcing the five standard verbs (`list`, `get`, `create`, `update`,
  `delete`) and requiring `on: "collection"` or `on: "item"` on custom collection actions. Every argument is a named
  member of the input object; position, short letter, environment variable, comma list and count are CLI metadata in
  `cli` (`.meta({ cli: {...} })` or `.annotate({ cli: {...} })`). `operand`, `switchOption`, `count`, `json` and `Path`
  are gone: use a member with `cli.position`, a boolean schema, `cli.count`, `jsonArgument(domain)` and
  `pathArgument()`. Shared arguments are `sharedArgument(name, schema)`, and the fixed-shape reserved arguments are
  `reserved.id`, `reserved.parent`, `reserved.where`, `reserved.sort`, `reserved.include`, `reserved.commit`,
  `reserved.planDigest`, `reserved.limit`, `reserved.cursor`, `reserved.all`, `reserved.dryRun`,
  `reserved.idempotencyKey`, `reserved.wait` and `reserved.timeout`, exported from `@journeykit/atip/zod` and
  `@journeykit/atip/effect`.
- **Operations in zod 4 or Effect Schema** ([D51](decisions/D51-schema-libraries.md)). An operation's `input` is a
  `z.object` or a `Schema.Struct`, and its outputs are zod schemas, Effect schemas or plain JSON Schemas. Both
  libraries take one path: Standard Schema decodes the input, and JSON Schema (draft 2020-12) publishes the catalog. A
  handler's data is what the published output schema describes (zod's output type, Effect's `Encoded`), sent as it is.
- **`defineTool` refuses what a catalog cannot state.** It checks collision and shape rules R1 to R5, parent-before-child
  collection order, `surface` (`v1`), standard-verb shapes, `reserved.id` on item operations and `reserved.parent` on
  child-collection operations, `where`/`sort`/`include` only on `read` operations of a collection with a query
  registry, argument names (lower camelCase, never ending in `Id`, never `json`/`input`/`help`/`version`), an argument
  check its JSON Schema leaves out, a restriction on a repeatable argument's list, a default a caller could not send or
  that varies between decodings, a domain outside ATIP-0020, a published schema outside ATIP-0022 7 rule 17, and every
  operation's `examples` against the five validation classes of ATIP-0024 1.1` step 2 and step 3. `defineTool` takes
  `surface`, `collections` (with `builtin.skills`), `operations` (with `builtin.schema`, `builtin.skillsList`,
  `builtin.skillsGet`), `errors`, `warnings`, `guides` and `idempotency`; `commands`, `groups` and `profile` are gone,
  and `runCommandLine` is `runCli(tool, argv)`.
- **Errors, `LIMITED`, `retryAfter` and `verdict`.** `defineError` takes a core code or a `<SUBJECT>_<CONDITION>` code
  across the sixteen conditions (`LIMITED` included); `refused` and default `retryable` follow from the condition, and
  `verdict: true` is accepted on `FAILED` codes that report a negative check verdict. A handler fails with
  `DefinedError.fail({ message, reason?, field?, hint?, expected?, received?, suggestions?, details?, data?, next?,
  warnings?, work?, retryAfter? })` or `CoreErrors.<CODE>.fail(...)` (including `CoreErrors.UNVERIFIABLE` and
  `SkillNotFound`). `hint` is an object (`{ text?, operation?, arguments?, missing? }`), `field` a JSON Pointer.
- **Answers, `meta.context`, destructive previews, accepted work, streams and batches.** A handler returns `data` or
  `answer(data, { next, warnings, page, work, coverage, truncated, output, unchanged })`. An operation's `context`
  resolver runs before `idempotencyKey` reservation and populates `meta.context` and `context.context`. Destructive
  operations take `{ plan, commit }` and verify `planDigest` (`PLAN_STALE` on mismatch). Start operations with `async:
  { monitor, reason? }` return `work: { id, createdAt, updatedAt }` (`meta.work` with `state: "working"`), and monitors
  can report wait progress via `context.progress(message)`. Stream operations emit events through `context.emit(event)`.
  CLI batches run with `batch: { name, schema, when?, maxItems }`.
- **Idempotency keys and unknown outcomes (`ATIP-0043 1`).** `defineTool({ idempotency: memoryIdempotencyStore() })` (or a
  custom `IdempotencyStore` with `reserve`, `claim`, `settle`, `release`, `markUnknown`) scopes keys to
  `[tool, operation, caller, meta.context, idempotencyKey]` and binds them to the normalised argument payload. A
  refusal (or a defect in a destructive `plan`) releases the key; a defect after entering the handler or `commit` answers
  `INTERNAL` and marks the key `unknown`. One repeat with the same payload claims the unknown key and runs
  `reconciliation.reconcile` (or re-runs a `replay-safe` operation without `reconciliation`); if the outcome remains
  unknown, it refuses with the operation's `REQUIRED` code and inspection step while keeping the key reserved.
- **HTTP (`fetchHandler`).** Folds `{collection}.{verb}` declarations into routes and methods under `{base}/{surface}`
  (`GET`, `HEAD`, `QUERY`, `POST`, `PATCH`, `DELETE`, `OPTIONS`), reassembles the input document from path (`id`,
  `parent`), URL query string (the six control arguments), `Idempotency-Key` Structured Field String header and JSON
  body, enforces the processing order of ATIP-0038 Table T10, returns `200`, `201` with `Location`, or `202` with `Location` on
  success and RFC 9457 `application/problem+json` with ATIP-0014 Table T3 statuses and `Retry-After` on failure, sets
  `Cache-Control` and `ETag` (answering `304` on `If-None-Match` for discovery), and serves
  `GET {base}/{surface}/openapi.json` (OpenAPI 3.2.1), `GET {base}/{surface}/schema/errors/{CODE}` and
  `GET /.well-known/api-catalog`.
- **MCP (`mcpHandler`).** Speaks MCP `2026-07-28` alone (`server/discover`, `tools/list` of `read`, `write`,
  `destructive`, `tools/call` with `resultType: "complete"`), emits `notifications/progress` on stream events and
  monitor waits when given a `progressToken`, and at L2 serves the Skills extension (`skills/list`, `skills/get`,
  `resources/*`) and the Tasks extension (`CreateTaskResult`, `tasks/get`, `tasks/update`, `tasks/cancel`,
  `subscriptions/listen`).
- **Wire shapes.** `Wire` holds the `atip/2` shapes in zod and `@journeykit/atip/validate` checks documents against
  them; `test/wire-parity.test.ts` holds them to the same verdict as `schema/` on every example.

Before (0.2, `atip/1`):

```ts
const memberShow = defineCommand(
  {
    path: ["member", "show"],
    summary: "Show one member",
    effect: { kind: "read" },
    operands: [operand("number", z.int(), { valueName: "NUMBER", help: "The member's number" })],
    input: z.object({}),
    outputs: [report("Member", "1.0", Member)],
    errors: [MemberNotFound],
    examples: ["acme member show 7 --json"],
  },
  (args) => (args.operands[0] === 7 ? Effect.succeed(ada) : MemberNotFound.fail({ message: "no member" })),
);
```

After (0.3, `atip/2`):

```ts
const members = defineCollection({ collection: "members", summary: "Members of the roster: get" });

const membersGet = defineOperation(
  {
    operation: "members.get",
    summary: "Show one member",
    effect: "read",
    input: z.object({ id: reserved.id }),
    outputs: [report("Member", Member)],
    errors: [MemberNotFound],
    examples: [{ id: "7" }],
  },
  (args) => (args.id === "7" ? Effect.succeed(ada) : MemberNotFound.fail({ message: "no member has id 7", field: "/id" })),
);
const acme = defineTool({ name: "acme", version: "1.0.0", level: "L1", surface: "v1", collections: [members], operations: [membersGet] });
process.exitCode = await runCli(acme, process.argv.slice(2));
```

## TypeScript 0.2.0 (never published)

No spec change; the protocol stays `atip/1` with the minors 1.1 to 1.6. `@journeykit/atip` moves every schema from
Effect Schema to zod 4 ([D47](decisions/D47-zod.md)). This is a breaking release for a tool author: the input and the
outputs of every command are now zod schemas. Handlers still return an `Effect`, and their error channel is still
typed by the declared errors.

- **Install.** `bun add @journeykit/atip effect zod`. `zod` (^4.6.7) is a dependency of the package; `effect` stays a
  peer. `ajv` is gone, and `@journeykit/atip/validate` needs no optional peer any more.
- **`defineCommand` takes a zod object.** An option is a field of `z.object({...})`; what its type does not say is
  `.meta({...})` (`description`, `valueName`, `defaultNote`, `env`, `flagOnly`, `short`, `commaList`,
  `domainDescription`), an optional option is `.optional()`, and a default is zod's `.default(value)`. `defaulted`
  is removed. `operand`, `report` and `artifact` take zod schemas, and the handler's arguments and result are typed
  from zod's output types.

  Before (0.1):

  ```ts
  input: Schema.Struct({
    round: Schema.Int.check(Schema.isGreaterThanOrEqualTo(1)).annotate({ valueName: "N", description: "Round" }),
    reason: Schema.optionalKey(Schema.String.annotate({ valueName: "TEXT", description: "Why" })),
    actor: defaulted(Schema.String, "canon").annotate({ valueName: "ACTOR_ID", description: "Actor" }),
    force: switchOption("Act without asking"),
  }),
  outputs: [report("Closed", "1.0", Schema.Struct({ round: Schema.Int, reason: Schema.NullOr(Schema.String) }))],
  ```

  After (0.2):

  ```ts
  input: z.object({
    round: z.int().min(1).meta({ valueName: "N", description: "Round" }),
    reason: z.string().meta({ valueName: "TEXT", description: "Why" }).optional(),
    actor: z.string().default("canon").meta({ valueName: "ACTOR_ID", description: "Actor" }),
    force: switchOption("Act without asking"),
  }),
  outputs: [report("Closed", "1.0", z.object({ round: z.int(), reason: z.string().nullable() }))],
  ```

- **Domains.** A zod check inside the domain profile becomes the option's `domain`: `.min`, `.max`, `.gt`, `.lt`,
  `.multipleOf`, string lengths, and `.regex(re)` with the `u` flag and no other. Any other check (`.refine`, a string
  format such as `z.email()`, `.trim()`, a `.refine` on the input object) is refused when the command is defined;
  declare it as a validator.
- **Published JSON Schemas.** They are `z.toJSONSchema` (draft 2020-12) of your schemas. A schema given
  `.meta({ id: "Name" })` is published under that name; one zod names itself (a recursive `z.json()`) under the
  output's name and a number. Integers no longer publish their safe range, nullable members are `type: [X, "null"]`,
  and an object's other members follow the zod object (`z.looseObject` publishes `additionalProperties: true`).
  `toolProfile`'s `reportExcessProperty` is removed: the object you declare says it.
- **The wire shapes.** The envelope, the error object, the registry rows, the `schema` documents, the guide, the batch
  report, the `--input` document and the stream line are one zod module, exported as `Wire` (a producer's reading)
  and `CallerWire` (a caller's of an earlier minor, spec 15.6), with `wireProblems`. They replace the Effect envelope
  Schemas (`SuccessEnvelope`, `FailureEnvelope`, `ErrorBody`, `ErrorDetail`, `Meta`, `NextStep`, `Warning`, `Page`,
  `Truncated`, `Code`, `SchemaVersion`); the types `Meta`, `NextStep`, `Page`, `Truncated`, `ErrorObject`,
  `RegistryEntry`, `ReasonEntry` and `WarningEntry` are their output types. `PlanDigest`, `PlanEffect`,
  `PreviewMembers` and `FieldPath` are zod schemas too.
- **`@journeykit/atip/validate`.** The same six functions, now checking against the wire shapes; a problem reads
  `/pointer message`. The package no longer ships a copy of `schema/`.
- **Errors.** `ArgumentsError` and `SelectionError` are `Data.TaggedError`s with the same members; an issue's message
  is zod's, and an unknown key is reported at its own pointer.

## 1.6.2 (2026-11-30)

A patch (15.1): no rule changes, so `meta.contractVersion` stays `"1.6"` and every tool and caller of 1.6 still
conforms.

- **Name.** ATIP now expands to Agent Transport-Independent Protocol ([D45](decisions/D45-name-transport-independent.md)).
  The acronym, the contract id `atip/1`, "ATIP L1 conformant", `atip check`, `@journeykit/atip` and the `atip` crate
  keep their names.
- **Decisions left the spec.** The spec and its annexes carry no decision: Appendix A (Decisions) and every citation of
  a decision are gone, and each decision, D1 to D48, is a record in [`decisions/`](decisions/README.md)
  ([D48](decisions/D48-decisions-outside-the-spec.md)). The citations in this file and in `approaches/` now link there.
- **Appendix B is Appendix A.** Prior art took the first appendix letter; no section number changed.
- **Directions recorded, not yet in the spec.** One protocol over the CLI, MCP and an HTTP API
  ([D46](decisions/D46-beyond-the-cli.md)), and zod instead of ajv in the TypeScript code
  ([D47](decisions/D47-zod.md)). Neither changes a rule or the code of this release.
- **Check.** `scripts/check.ts` checks the section references of the whole spec, Appendix A included, since no
  appendix of decisions exists to special-case.

## TypeScript 0.1.1 (2026-11-18)

- **Option order.** The options the package adds (`--input`, `--fields`, `--commit`, `--plan-digest`) now stand
  between a command's own options and the tool's shared ones, and `--json` stays last. A tool that lets the package
  add `--input` keeps its earlier order in `--help` and in a refusal's `expected` list; a 1.4 document is unchanged.

## TypeScript 0.1.0 (2026-11-17)

No spec change; the spec stays 1.6.1. This is the first release of the TypeScript package `@journeykit/atip`
(`packages/atip`, npm), which implements approaches/typescript.md §3 for tools on Effect 4. It supports the minors 1.1
to 1.6 (`CONTRACT_VERSION` `"1.6"`).

- **What it gives.** `defineCommand` (an Effect Schema `Struct` as the input, typed handler arguments and error
  channel), `defineError` and `defineWarning`, `defineTool` (tree, group and command documents, the `--schemas` answer,
  error and warning registries, `schema` and `skills show`), the argv parser and the `--input` merge, the runner
  `runCommandLine`, cursors, plan digests with `runDestructive`, field paths, next steps, envelope Schemas, and
  `@journeykit/atip/validate`.
- **Contract options and codes come from the package.** `defineTool` adds `--json` to every command, `--input` to
  writes and to a read that declares a batch, `--fields` where an output declares `fields`, and `--commit` and
  `--plan-digest` (each requiring the other) to a destructive command. It lists the `INPUT_*` codes with `--input` (a
  1.4 document implies them), `PLAN_STALE`, `CURSOR_INVALID` with `--cursor` and `BATCH_INCOMPLETE` with a batch.
  `profile.contract` rewords the help texts, chooses the commands that take `--input`, and names finer codes
  (`commitPairCode`, `fieldsCode`). A tool's own option of a reserved name replaces the package's.
- **Batches (spec 10.11).** The runner checks every item first: the first refusal answers for the whole batch, with
  its pointer under `/<index>`. It then runs the items in order and stops at the first that fails, which gives
  `BATCH_INCOMPLETE` with the items `written`, `unchanged`, `failed` or `skipped`. `batchReport` builds the report. An
  empty batch is `INPUT_INVALID` (`EMPTY`), and one over `maxItems` is `INPUT_TOO_LARGE` (`TOO_MANY_ITEMS`).
- **Checks when a tool is defined.** Domain patterns must use the dialect of the declared minor (`\p{White_Space}` and
  `\P{White_Space}` from 1.5). The other checks are comma lists, path shape, one meaning per option name (tool-wide
  below 1.6, per group from 1.6), code names, finer replacements of `USAGE`, and every code a command lists being
  registered. The checks are exported for tools that keep their own command records.
- **Cursors** are bound by `sha256:` and the SHA-256 of the binding's RFC 8785 text (format version 2).
- **Schemas.** The package publishes `schema/`, a byte-identical copy of the spec's `schema/` that a test checks.
  Its tests read `examples/` in place, the plan digest vectors included.
- **Releases.** The tag `atip-ts-vX.Y.Z` publishes the package (`.github/workflows/publish-ts.yml`). CI's
  `typescript` job runs the typecheck (the negative type tests included), the tests, the build, and the built package
  under Node and Bun.
- **Not yet in the package:** stream outputs, `async` report rules, `--operation` and its operation store, and running
  a destructive handler from the runner itself (the tool's `execute` hook calls `runDestructive`).

## Crates 0.4.1 (2026-11-15)

- **`atip-check` 0.4.1:** reports and code cite the sections of the current spec, not of 1.2; a test checks each exists.

## Crates 0.4.0 (2026-11-15)

No spec change; the spec stays 1.6.1. `atip` 0.3.2 is unchanged, except that its next release declares
`rust-version = "1.99"`.

- **Rust versions.** The workspace develops on Rust 1.100.0 (`rust-toolchain.toml`); `atip-check` 0.4.0 declares
  `rust-version = "1.100.0"` and needs Rust 1.100 or later to build. The published library `atip` keeps its own floor,
  `rust-version = "1.99"`, which a CI job (`msrv`) builds and tests on. The lint set, `clippy.toml`, a cargo-deny policy
  (`deny.toml`, a `deny` CI job) and one platform module per crate follow the workspace's Rust rules
  (`docs/rust-coding-rules.md`); behaviour is unchanged.
- **`atip-check` 0.4.0: the checker speaks ATIP 1.6 at L2.** The command line is clap's, projected by the `atip` crate:
  `atip schema` answers the tree (`level` `L2`), the group `skills`, each command's document (`schema check --json`), its
  schemas (`--schemas`), the error and warning registries (`--errors`, `--error CODE`, `--warnings`, `--warning CODE`),
  and a call builds the one document it answers (`Described::of_models`). Every envelope declares `contractVersion` `1.6`
  (it said `1.4`). The first line of every `--help` points at `atip schema --json` and `atip skills show`, and `--help
  --json` and `--version --json` refuse with the hint `atip schema <PATH> --json` and `atip --version`. `atip check`
  keeps its options, defaults and behaviour; its help is rendered by clap with the same text. CI checks the claim with
  the release binary: `atip check --bin atip --fixture crates/atip-check/tests/self/atip.fixture.json --level L2 --deep
  --contract 1.6` (the fixture moved from `crates/atip-check/atip.fixture.json`).
- **`atip skills show [NAME] [--json]`** (spec 14): the guide for agents, built into the binary from
  `crates/atip-check/guides/checker.md` (how to read the surface, run the checks, read the report and write a fixture).
  Of the rest of L2, `atip` has no `write` or `destructive` command, no `async` command and no stream, so `--input`, the
  destructive exchange, long-running work and streams do not apply (spec 3.3, 10.1: `--input` is MAY on a `read`);
  `check` is a `read` whose `effectNote` names the scratch copies it makes and removes.
- **Codes.** The registry follows the code-name convention, each own code built from its condition (`CodeInfo::of`). One
  rename: a scratch space that cannot be used was `INTERNAL`, which means a bug; it is now `SCRATCH_UNAVAILABLE` (exit 2,
  retryable) while the fixture state is built, before any check runs, and `SCRATCH_FAILED` (exit 1, retryable) once the
  checks run. Every other code keeps its name, exit and retryability; `UNKNOWN_COMMAND` and `COMMAND_REQUIRED` at the
  root list `check`, `schema` and `skills` in `expected` (and `show` under `skills`). A test proves the codes `atip`
  emits and the registry agree both ways.

  | 0.3.3 | 0.4.0 |
  |---|---|
  | `INTERNAL` (exit 1) for a scratch space that cannot be used | `SCRATCH_UNAVAILABLE` (exit 2, retryable) before the checks run; `SCRATCH_FAILED` (exit 1, retryable) after |

- **Smaller changes.** `--jobs` takes 1 to 9007199254740991 (spec 9.7.5; it took any whole number). A relative `TMPDIR`,
  and a `--bin` found through a relative entry of `PATH`, are taken from the working directory once, when the run starts.
  The hints that named `atip --help` or a template now name a runnable `atip schema` call.
- **What clap parses differently.** clap reads argv in order and checks each value as it reads it, so a few malformed
  lines are answered differently (still exit 2, still a registered code):
  - a `--level` or `--contract` value outside its domain is refused before a missing `--bin` or `--fixture` is reported;
  - `--help` after an invalid value is refused with that value's `USAGE` instead of printing help;
  - `atip -- check` is `USAGE` (an operand at the root), not a run of `check`;
  - `--bin -x` reports `-x` as an unknown option instead of `--bin` as missing its value.

  An argument that is not UTF-8 is refused with `USAGE`, `field: ARGUMENT`, as before.
- **Generated spec.** `docs/atip.cli.json` holds the tree, every group and command document and schemas answer, the registries and
  the environment variables `atip` reads, generated from the code (`ATIP_CHECK_BLESS_CLI_SPEC=1 cargo test -p atip-check
  --test cli_spec` rewrites it) and equal to what `atip schema` answers; `docs/atip-vocabulary.tsv` is the vocabulary of
  its value names, tested both ways.

## Crates 0.3.3 (2026-11-14)

No spec change; the spec stays 1.6.1.

- **`atip-check` 0.3.3:** `atip check --deep --jobs N` runs up to N independent invocations at once, each in a fresh copy
  of its own (default: half the processors, at most 4; `--jobs 1` is one at a time). The calls that run alongside each
  other are the ones a plan made independent: the per-code `schema --error`/`--warning` calls, the documents of the
  commands, and the help, example, constraint, domain, number, comma-list, validator, check-order, `--input` and
  effects probes built from them. Discovery, chains in one sequence, the terminal and timed runs, the `notRun` commands
  and, when the fixture has a probe, the calls of commands that are not reads run alone. Outcomes are logged in the
  order of the plan, so the report does not depend on N (approaches/checker.md 3.2).

## Crates 0.3.2 (2026-11-14)

No spec change; the spec stays 1.6.1.

- **`atip-check` 0.3.2:** a `--deep` run takes about a third to a half less time. Each sequence's scratch copy is one
  `clonefile(2)` on macOS (falling back to the per-entry copy), a snapshot hashes only files whose size, modification
  time or status-change time differ from the template, the checker waits for a child's exit instead of polling every
  5 ms, and finished sequences are deleted in the background. Reports are unchanged.
- **`atip` 0.3.2:** the `schema` answers cost what they answer. `Described::of_models`
  takes each command as its whole document or as its `Surface` (its options and whether it has `input` and an output
  with `fields`, all the tree's shared options read), so a tool that answers one call builds one document; the answers
  are the ones `Described::new` writes, byte for byte. A domain `pattern` is compiled once per process for
  `domain::pattern_problem` and the judge of `domain::admits` (it was compiled on every check); `project::add_schema`
  compares a definition with the one held without copying it on every pass; `Described::new` keys an option definition
  without allocating for one it has seen. `examples/describe_bench.rs` is the size-axis benchmark (N commands × K
  shared options).

## 1.6.1 (2026-11-14)

A patch (15.1) from implementer feedback on 1.6. No rule changes; `meta.contractVersion` stays `"1.6"`.

- **Comma-free string patterns are recorded (rule 18, Annex V2).** `scripts/check.ts` accepts only patterns recorded in
  `scripts/regex-cases.json`, and none fit a string comma list of free-form ids (with `/` and `.`). The record now has
  `^[^,]+$` (any non-empty value without a comma) and `^[^,\p{White_Space}]+$` (the same without white space, for
  ids; a document that declares 1.5 or later), each with cases in both engines.
- **Crates.** `atip` 0.3.1: in a document that declares 1.6, a name whose definitions differ in value name or value
  type is not shared in the tree's `options` (a tree option is tool-wide; Annex S1 item 4 scopes the rest to a group).
  `atip-check` 0.3.1 builds on it; both are published on crates.io, and the `atip` binary on npm (`@journeykit/atip-check`).

## 1.6.0 (2026-11-13)

A minor (15.1) from implementer feedback ([D42](decisions/D42-comma-lists.md)-[D44](decisions/D44-option-scope.md)). Its two optional members and the scoped one-meaning rule bind only
documents that declare `meta.contractVersion` `"1.6"`; a tool that declares 1.0 to 1.5 stays conforming as that minor,
held to that minor's release text (15.7, which now names `v1.5.0`). No document changes shape.

- **Comma lists (9.7.6, 4.2.2, Annex S2 rule 18).** A repeatable option of valueType string, integer, number, path or
  enum may declare `commaList: true`. A comma is then never part of one of its values: its domain admits none (rule
  18: no possible value or default element with a comma, and a string or path comma list has a `pattern` that cannot
  match one). Each argv value and its `env` value are split on `,` (the one separator; nothing else can be declared)
  into values in order, each checked as one value; occurrences add up (`--tag a,b --tag c` is three values); an empty
  piece is refused like an invalid value, with the piece as `received`. `default` and `--input` are typed arrays and
  are not split; the derived fragment schema is unchanged. Without the member a comma is part of the value. A tool may
  write either form, a caller may give either.
- **Path shape (4.1.1, 9.3, Annex S2 rule 19).** The two-word SHOULD ([D11.14](decisions/D11-revision-1-questions.md)) is withdrawn. A tree may declare
  `pathShape`, one kebab-case label per word of a full-length path (`["product", "noun", "verb"]`); no path is longer
  (rule 19); in a shorter path only the last word, the verb, has a fixed role. A tree without one SHOULD keep paths to
  three words.
- **One meaning per group (Annex S1 item 4).** In a 1.6 document an option name has one value name, value type and
  meaning within its group (the path without its verb). A shared tree option, an own option that takes its name, and a
  switch or count keep one meaning tool-wide. Across groups a name may mean different things, and then uses a different
  value name (`--group MEMBER_GROUP`, `--group DEPLOY_GROUP`); the same value name means one thing in every group.
  A caller of 1.5 reads each command's options from that command's own document, as before, so nothing it does changes
  ([D44](decisions/D44-option-scope.md), 15.10).
- **Versioning (15.1, 15.7, 15.10).** 15.7 gains the row 1.0-1.5; 15.10 says what 1.6 means for callers: a 1.5 caller
  ignores both members and gives values one per occurrence, which every 1.6 tool accepts, and its domain check refuses
  a value with a comma rather than letting the tool split it. [D32](decisions/D32-paging-and-selection.md)'s reference to 15.10 now names the 1.2 text.
- **Schemas, `scripts/check.ts`, examples.** `schema-doc.schema.json`: `commaList` on an option (requires `repeatable`
  and a single-value valueType) and the tree's `pathShape`, both `x-atip-since: "1.6"`. `check.ts` knows 1.6, splits an
  example's comma-list values (an empty piece fails), refuses both members below 1.6, checks rules 18 and 19, and now
  checks Annex S1 item 4 between a tool's command documents (tool-wide below 1.6, per group from 1.6). New: `acme
  member select` (1.6, `--tag` and an enum `--role` as comma lists, with `--input`), its `input-` document, the
  `umbrella` tree (1.6, three-word paths under a `pathShape`) and `acme deploy history` (1.6, `--group DEPLOY_GROUP`
  beside `member select`'s `--group MEMBER_GROUP`). Invalid: each member in a 1.5 document; `commaList` on a
  non-repeatable option; an example with an empty piece; a string comma list whose pattern admits a comma; `--input`
  items with a comma (string and enum); a `pathShape` label given twice; a path longer than the shape; `deploy history`
  reusing `MEMBER_GROUP` with another value type, giving the shared `team` its own meaning; a switch's name with a
  value elsewhere. `caller-*` examples now model a later minor as 1.7.
- **Crates.** `atip` 0.3.0: `Minor::V1_6`, `CONTRACT_VERSION` `"1.6"`; `OptionDoc::comma_list` (a public field), read
  from clap's `value_delimiter(',')` by the projection (another delimiter is `Problem::Delimiter`), with clap's default
  strings split as clap splits them, and written as `commaList`; `Described::path_shape`; `Described::new` refuses a
  comma list below 1.6; `document_problems` checks rule 18 (`domain::pattern_admits_comma`, on `regex-syntax`).
  `atip-check` 0.3.0: see `approaches/checker.md` (the claim 1.6, the row `L1.comma-list`, rule 19 in L1.tree, L1.depth
  reading `pathShape`, per-group L1.one-meaning). A `--contract` preview whose report has `passed: false` now exits 1
  with `LEVEL_FAILED`, keeping its "not a level claim" statement; a passing preview exits 0 (#13, resolving #11). The
  L1.paging changed-filter probe always gives a value other than the paged invocation's (each element of a repeatable
  option is avoided, a free value may be changed), and is undecided, never failed, when none can be made (#14).
  `L2.input-refusals` accepts any usage refusal for a comma item in a document (`USAGE`, its registered replacement or
  the argument's own code). `Described::path_shape` refuses a shape shorter than a path of the tree (rule 19).

## 1.5.0 (2026-11-05)

A minor (15.1) from implementer feedback ([D41](decisions/D41-white-space-pattern.md), issue #12). Its one addition binds only documents that declare
`meta.contractVersion` `"1.5"`; a tool that declares 1.0 to 1.4 stays conforming as that minor, held to that minor's
release text (15.7, which now names `v1.4.2`). No member, option, code or document kind is added, and no document
changes shape.

- **White space in domain patterns (Annex V2).** In a 1.5 document a `pattern` may use `\p{White_Space}` and
  `\P{White_Space}`, outside and inside a class: the Unicode binary property, which Rust `regex` and ECMAScript with the
  `u` flag both read by that name, so a caller passes the pattern on unchanged. It is the one addition to the profile
  beyond I-Regexp, and only that spelling is admitted. `\s`, `\S` and the other multi-character escapes stay
  forbidden: Rust's `\s` has U+0085 and not U+FEFF, ECMAScript's the reverse. V2 gives the pattern for "one non-empty
  line with no leading or trailing white space", `^\P{White_Space}([\P{White_Space}\p{Zs}\t]*\P{White_Space})?$`,
  which shuts out the seven line terminators (LF, VT, FF, CR, U+0085, U+2028, U+2029) as the white space that is
  neither Zs nor a tab. No named "trimmed single line" domain is added.
- **Versioning (5.1, 15.1, 15.4, 15.7, 15.9).** 15.1 now says that a rule stated for the documents or tools of a minor
  ("a 1.4 document") binds those of every later minor unless a later minor changes it (15.7 lists each change), so a
  1.5 tool keeps every 1.4 rule; 5.1 reads "1.4 or later". 15.4's row for an unknown domain keyword also covers a
  pattern outside the caller's profile: the caller skips that check, the tool still enforces it. 15.7 gains the row
  1.0-1.4 (no `\p{White_Space}` in a pattern); 15.9 says what 1.5 means for callers: a 1.4 caller that checks patterns
  against its release's profile may refuse the escape or skip that check, one that compiles them as JSON Schema
  validators do reads it as 1.5 means it.
- **`scripts/check.ts` and `scripts/regex-cases.json`.** The pattern profile is checked per declared minor, with the
  escape allowed from 1.5. A case may carry `formSince`: it has the form only from that minor on, and `check.ts`
  verifies the form at every minor. New cases: `\p{White_Space}` and `\P{White_Space}`, outside and inside a class,
  on U+0085, U+FEFF, U+00A0, U+2028, U+3000, tab and space; the V2 pattern on values inside and outside it; `\s` and
  `\S` on the two code points where the engines differ; aliases (`space`, `white_space`) outside the form.
  `scripts/regex-parity` confirms the Rust column (114 cases).
- **Examples.** `acme member find` declares 1.5 and uses the V2 pattern, a standalone document beside acme's 1.4 tree;
  the same document declaring 1.4, and one with `\S` at 1.5, are rejected. `caller-*` examples now model a later minor
  as 1.6.
- **Crates.** `atip` 0.2.0: `Minor::V1_5`, `CONTRACT_VERSION` `"1.5"`, `domain::WHITE_SPACE_SINCE`;
  `domain::profile_problems`, `domain::pattern_problem` and `constraint::document_problems` take the declared minor.
  `atip-check` 0.2.0: `atip check` knows the claim 1.5 and judges `L1.patterns` and Annex S2 rule 3 at the claimed
  minor; the values of a domain are judged with any pattern both engines read alike, and a Unicode-version difference
  in `White_Space` is told apart like one in a general category.

## 1.4.2 (2026-11-04)

A patch (15.1) from implementer feedback on 1.4 ([D40](decisions/D40-patch-1-4-2.md)). No rule changes strength; `meta.contractVersion` stays
`"1.4"`.

- **None for a repeatable option (10.5).** A caller writes none by omitting the key, as for `operands`; a 1.4 tool may
  read `[]` as absent or refuse it with `INPUT_INVALID` and the key's pointer. The derivation of 9.9.2 is unchanged
  (1.4.1 admitted `[]`); making `[]` invalid with `"minItems": 1` is a 1.5 candidate.
- **`--version --json` resolves its path first (4.4.1),** as `--help --json` does: `<tool> nosuch --version --json`
  answers `UNKNOWN_COMMAND`.
- **`approaches/checker.md`:** L1.help-json adds `<tool> nosuch-xyz --version --json` in the deep mode;
  L2.input-refusals sends `[]` for each repeatable option at a 1.4 claim and accepts either answer; L1.schemas names
  the 1.4.x derivation; two seeded rows.

## 1.4.1 (2026-11-04)

A patch (15.1) from implementer feedback and round 23 ([D39](decisions/D39-patch-1-4-1.md)). No rule changes strength; `meta.contractVersion` stays
`"1.4"`, and a tool or caller that conformed to 1.4.0 still conforms.

- **Compactness is whitespace only (5.1).** A compact document has no space, tab, CR or LF outside strings; number
  spellings (`60.0`) and escapes (`\u00e9`) are the tool's. `scripts/check.ts` tokenises the text instead of comparing
  it with `JSON.stringify(JSON.parse(line))`, which also rewrote numbers and escapes and rejected compact output of a
  Rust serializer; `approaches/checker.md` L0.compact says the same. New example
  `report-acme-filter-test-number-escape.json`; the indented invalid examples stay.
- **7.3.2** names finer parse codes per 7.2 in documents that declare 1.3 or later (it said "a 1.3 document"). The
  implied replacements of `USAGE` in a 1.4 command document stay as in 1.4.0. `check.ts` no longer reads a code's
  `meaning`: it accepts a registered exit-2 non-core `*_INVALID` or `*_REQUIRED` code listed or left out. It also
  rejects a stream file that starts with a blank line, and reports which document holds whitespace instead of an
  offset.
- **15.1 MINOR row** covers members a change replaces as well as members it leaves out.

## 1.4.0 (2026-11-04)

A minor (15.1): a small, compact self-description for agents, and distinct roles for `--help` and `schema` ([D38](decisions/D38-compact-self-description.md)). Its
new MUSTs bind only documents that declare `meta.contractVersion` `"1.4"`; a tool that declares 1.0 to 1.3 stays
conforming as that minor, held to that minor's release text (15.7). Envelopes, registries and stream lines keep their
shape and are only compact. The tree, group and command documents change shape, but every member 1.4 leaves out
reads, when absent, as the earlier minor's default or as a feature not offered, so a caller of 1.3 or earlier uses
less of the tool, never more; 15.1's MINOR row now allows exactly that for the self-description (15.8).

- **Compact JSON (5.1).** Every JSON document a 1.4 tool prints has no whitespace outside strings (SHOULD before).
- **`--help` and `schema` (4.4.1, 9).** `--help` is text for people; `schema` is the machine self-description. In 1.4
  `--help --json` refuses with `USAGE`, `field` `--help` and a `hint` naming `schema` (after the path is resolved, so
  an unknown word answers `UNKNOWN_COMMAND`), and `--version --json` refuses with a `hint` `<tool> --version`, so JSON
  mode always prints an envelope; earlier minors MAY still answer `--help --json` with the `schema` document.
- **The command document is the call surface (9.5, 9.9.3).** It embeds no JSON Schema. `schema <PATH> --schemas`
  answers with `kind: "schemas"`: exactly the schemas the command's refs reach (refs keep the form `#/schemas/<Name>`
  and resolve there), the derived fragment schema as `Input`, and the validators' `rejects`, which are test material
  rather than the call surface.
- **The fragment schema is derived (9.9.2).** It is no longer declared as `input.schemaRef`: the options and 9.7.2
  determine it, so a declared copy could only disagree. The `--schemas` answer carries it, so a caller need not
  derive it.
- **Shared options are defined once (9.3, 9.5).** The tree's `options` holds options that commands share; a command
  names them; a name may also be a reserved option's (4.5), whose shape is fixed. A command that needs another
  `required`, default or enum subset declares the option in full.
- **Implied options and codes are not listed (9.5, 7.3.1).** `--json` always; `--input` with `input`; `--fields` with
  an output's `fields`. Codes: `USAGE` and its registered finer replacements (7.3.2), `INTERNAL`, `INPUT_*` with
  `input`, `BATCH_INCOMPLETE` with a batch, `PLAN_STALE` with `--commit`, `OPERATION_REUSED` with `--operation`,
  `CURSOR_INVALID` with `--cursor`. `--commit` and `--plan-digest` are listed whenever offered, so the command document
  alone says whether a bare run of a destructive command acts or previews; paging options stay listed (a per-command
  default and bound; `--all` is optional).
- **Defaults are absent (9.5).** `required`, `repeatable`, `variadic`, `flagOnly`, `async` false; `default` null
  (false for a switch, 0 for a count); `valueType` string; `valueName` the upper-cased name; an output's `kind` report
  and `schemaVersion` 1.0; `input.batch` false; empty lists. `path` (the words of `command`), `input.option` and a tree
  entry's `kind: "command"` are gone.
- **Versioning (15.1, 15.4, 15.6, 15.7, 15.8).** The MINOR row allows a self-description change whose left-out
  members read, when absent, as the earlier default or a feature not offered; absent members have their defaults; the
  published schemas cover every minor (`x-atip-until: "1.3"` on members 1.4 no longer carries, `default` on members it
  omits at their default), and a caller validates against the schemas of its own release; 15.7 gains the 1.0-1.3 row;
  15.8 is "1.4 and callers". Annex S2 rules 1, 2, 4, 8, 10, 13 and 14 read both forms; rule 17 is
  new.
- **Schemas, examples and `scripts/check.ts`.** `schema-doc.schema.json` covers 1.0-1.4. `check.ts` knows 1.4:
  compactness, absent defaults, implied options and codes, shared and reserved option names, the derived fragment schema
  and the `--schemas` answer (refs resolved there, `Input` equal to the derivation, `rejects`); documents of 1.0-1.3
  must still carry the members the schema no longer requires. acme declares 1.4, stored compact, with one
  `schema-schemas-acme-<command>.json` per command; canon and ledger stay 1.0 and tally 1.1; `caller-*` examples model a
  later minor as 1.5. Twenty-six new invalid examples break the 1.4 rules one by one; `caller-*` self-description
  examples are in the 1.4 form.
- **Approaches.** `migration.md` §9 (From 1.3 to 1.4); `checker.md`: `L0.compact` is M for a 1.4 claim, new rows
  `L1.schemas` and `L1.help-json`, the full option set and derived fragment where rows read them; `implementation.md`
  §8 (producing the 1.4 self-description); `rust.md` and `typescript.md` describe the 1.4 serializer.

Sizes, compact bytes of the whole `schema` answer (newline excluded). acme's files are the examples; canon's, ledger's
and tally's 1.4 forms are computed from their 1.0/1.1 examples by the 1.4 rules (canon with `repo`, `as`, `actor`,
`role` and `session` as shared options, ledger and tally with none).

| Document | before 1.4, pretty | before 1.4, compact | 1.4 form | its `--schemas` answer |
|---|---|---|---|---|
| canon `finding close` | 10,876 | 6,732 | 3,088 | 1,831 |
| canon `finding list` | 5,816 | 3,441 | 1,396 | 1,069 |
| canon `purge` | 9,396 | 5,793 | 1,714 | 2,837 |
| canon `skills show` | 2,229 | 1,538 | 884 | 272 |
| canon tree | 2,404 | 1,635 | 2,060 (holds the 667-byte shared options) | — |
| ledger `entry list` | 3,911 | 2,392 | 1,044 | 834 |
| tally `entry list` | 3,890 | 2,379 | 1,041 | 799 |
| acme `build` | 3,780 | 2,299 | 990 | 841 |
| acme `deploy start` | 2,653 | 1,836 | 1,084 | 530 |
| acme `deploy status` | 2,368 | 1,488 | 800 | 449 |
| acme `filter test` | 4,853 | 2,903 | 1,407 | 1,041 |
| acme `lint` | 3,544 | 2,135 | 730 | 979 |
| acme `member export` | 3,080 | 1,774 | 542 | 871 |
| acme `member list` | 7,214 | 4,099 | 1,293 | 2,251 |
| acme `member roster` | 2,476 | 1,469 | 547 | 561 |
| acme `member show` | 3,316 | 1,801 | 590 | 1,094 |
| acme `member tag` | 5,562 | 3,434 | 1,354 | 1,483 |
| acme `page label` | 4,044 | 2,620 | 1,234 | 781 |
| acme tree | 3,891 | 2,409 | 1,928 | — |

What an agent reads to call one command it knows by name (tree once, then the command document): canon
`finding close` 8,367 → 5,148 bytes; acme `member tag` 5,843 → 3,282 bytes; acme's tree and all eleven command
documents 28,267 → 12,499 bytes.

## 1.3.1 (2026-11-03)

A patch (15.1) from the reference checker's L2 questions ([D37](decisions/D37-checker-description.md)). No member, option, rule strength or document kind is
added; `meta.contractVersion` stays `"1.3"`, and a tool or caller that conformed to 1.3.0 still conforms.

- **Spec 7.2.2.** The `INVALID` row's caller action: "changes the value `field` names (with no `field`, as `hint`
  says)", for a configuration file the caller did not name.
- **`approaches/checker.md` follows canon's `atip-check`** (non-normative, spec 3.7):
  - `--level` and L1.tree: a tree at or above the claimed level meets it (levels are cumulative); above it, the report
    says the higher claim went unchecked.
  - §4: snapshots count files only; a directory made to hold an allowed file is not an effect; the `allowedEffects`
    glob is defined (`*` one segment, `**` many, `?` one character, `~/` for `HOME`); one owner per invocation kind
    (`schema` L1.no-state, `skills show` L2.skills, the rest L2.effects).
  - §5: an unlisted write never makes a check `unsupported`; a `notRun` command refused at its start with a registered
    precondition code is `unprovided` (any other refusal is a fixture error); the async `worker` is the environment
    variable set to the outcome word, an outcome `outcomes` leaves out makes L2.async `unprovided`, and a `timeout` wait
    gets `--timeout 1s`.
  - §2: a finer replacement of `USAGE` is a registered exit-2 code whose `field` names an argument.
  - L2.input-refusals: a size refusal's `field` is `--input`. L2.input-fragment, -normalise and -env: `data` is
    compared without the paths that differ between two runs of the argv form. L2.input-env probes only an option that
    alone declares its variable (none: `unsupported`). L2.input-dash-values: up to four candidates; a precondition
    refusal leaves one undecided and the next is tried; a refusal naming the argument with `received` the value
    passes. L2.input-pointer and L2.batch-preflight: a constraint on a flag-only argument is given on argv, and one no
    item can break is skipped.
  - L2.idempotency leaves `allowedEffects` paths out of the repeat comparison only for a side effect the command's
    `effectNote` names, and lists them. L2.async always checks the start and that `next[0]` is a `read` command; the
    outcomes only when `next[0]` carries `--wait`, and only that part is `unsupported` without it.
    L2.destructive-preview and -stale read `--plan-digest=<digest>` as one word.
  - §7.2: six seeded rows for these verdicts.

## 1.3.0 (2026-11-03)

A minor (15.1) that restates the contract as a protocol ([D36](decisions/D36-protocol.md)). It adds no member, option, document kind or enum
value, and no schema changes shape. Its new MUSTs bind only a document that declares `meta.contractVersion` `"1.3"`;
a tool that declares 1.0, 1.1 or 1.2 stays conforming as that minor, held to that minor's release text (15.7), and
a 1.2 caller reads every 1.3 document (15.8). Section numbers below are 1.3's; `approaches/migration.md` §8 maps the
1.2 sections.

- **A protocol document.** The spec is reorganised around the messages that cross the boundary between caller and
  tool: 1.3 lists the exchanges; 4 is the invocation (the command tree, argv syntax, output selection, help, reserved
  options; the rules of command design and tool-wide options, formerly 4 and 9, are Annex S1); 5-8 the response
  (output channels, envelope, errors, exit status); 9 the self-description; 10 input documents; 11 the destructive
  exchange; 12 long-running work; 13 streams. Sections 1-16 are about 720 lines and 7,400 words against 1,584 lines
  and 20,000 words in 1.2.1, with
  algorithms, profiles and rule lists in three normative annexes (Annex F field selection, Annex V domains and
  numbers, Annex S command design and self-description rules) and rationale and history in the decisions appendix (now
  `decisions/`) and `approaches/`. It gains the code-name convention, the exchange table and the earlier-minor table.
- **Conformance is defined by the spec (3).** A claim is that the tool follows the rules of its level for its minor
  (3.5); the checker is a tool that tests the spec and gathers evidence (3.7, `approaches/checker.md`), no longer the
  definition of a level (1.2's 3.5 and 17 are gone).
- **Error code names (7.2).** A tool's own code is `<SUBJECT>_<CONDITION>`: the subject a noun phrase, the condition
  one of fifteen with a fixed exit and a default retryability: `INVALID`, `REQUIRED`, `NOT_FOUND`, `EXISTS`,
  `CONFLICT`, `STALE`, `EXPIRED`, `DENIED`, `UNSUPPORTED`, `TOO_LARGE`, `CORRUPT`, `UNAVAILABLE` (exit 2; only
  `UNAVAILABLE` retryable) and `FAILED`, `INCOMPLETE`, `TIMEOUT` (exit 1; `TIMEOUT` retryable by default, and each of
  the three registered retryable exactly when repeating the same invocation is safe; the error's `retryable` stays
  authoritative). Each condition says what kind of step the caller takes; the subject and `hint` name it. The subject
  is never empty. `TIMEOUT` is only for a command that waits (12.3); `TOO_LARGE` is a request too big, too many or too
  costly, a value outside its domain is `INVALID`, and a rate or quota that clears with time is `UNAVAILABLE`;
  `CORRUPT` is state the tool itself keeps or wrote, `INVALID` a value the caller or its user supplied (configuration
  included); an unreadable file is `DENIED`, `UNAVAILABLE` or, by its content, `INVALID` or `CORRUPT`. A verdict the
  command must pass before its work (a gate, an approval) is a precondition (8.3): exit 2, whatever the command calls
  it. Conditions bind `error.code` only, never a warning that shares the name. Situations
  that differ in retryability are different codes; reason names are a namespace of their own per code. Finer parse
  codes are `OPTION_INVALID`, `OPTION_REQUIRED` (7.3.2). 12.4's refusal of a repeat it cannot reconcile is a
  `REQUIRED` code. MUST for a 1.3 document (7.2.3); warning codes SHOULD take the same shape (7.2.3, last sentence).
  `approaches/migration.md` §8 shows renames of canon's codes as examples. Replaces 1.2's stage-naming SHOULD in 8.3.
- **Core codes (7.3).** The twelve codes every tool shares keep their names (five predate the grammar: `USAGE`,
  `UNKNOWN_COMMAND`, `INTERNAL`, `UNVERIFIABLE`, `OPERATION_REUSED`; renaming a core code is `atip/2`).
  `STOPPED_MIDWAY` is no longer a core code in a 1.3 document: a stop part-way after effects is the tool's own
  `INCOMPLETE` code whose `reason` is the refused code (8.3.2). It stays a core code in a document that declares 1.2.
  15.1's MINOR row now allows a minor to withdraw, for its own documents, a core code the previous minor only
  recommended.
- **Warning registry (7.5.2).** A 1.3 tool keeps its warning codes in the warning registry; the error registry holds
  a warning code only when it is also an error.
- **Rules moved to `approaches/implementation.md`** (recommendations for a 1.3 tool, still MUSTs for a 1.2 tool): the
  order among the stateless checks of 10.7 step 6 (stateless checks still precede any state read); which argument a
  constraint's `field` names when several qualify (9.8.1 keeps: one the caller can add or remove); whether an argument
  given at its default value changes a cursor's binding, and the exact content of the next-page entry (an `env` value
  still binds a cursor, 6.9); the argv conversion of an `--input` document (10.9 keeps: the answer equals direct
  validation); the reasons behind the pattern form and the cross-engine record (9.7.4 and Annex V2 keep the form); the text-mode
  error form (1.2's 7.4); a procedure for naming codes.
- **Earlier minors (15.7, 15.8).** One table of what differs for a caller in a document of 1.0, 1.1 or 1.2; 1.2's
  15.9 and 15.10 histories are condensed into it.
- **Examples and `scripts/check.ts`.** acme declares 1.3 and follows the convention (`DEPLOYMENT_FAILED`,
  `DEPLOYMENT_TIMEOUT`, `DEPLOYMENT_DENIED`, `DEPLOYMENT_INCOMPLETE` in place of `STOPPED_MIDWAY`, `TAG_INVALID`);
  canon and ledger stay 1.0 and tally 1.1. `check.ts` knows 1.3: code names, condition exits and retryability, warning
  codes in the warning registry; `STOPPED_MIDWAY` is reserved only in a 1.2 document. New invalid examples break each
  1.3 rule; `caller-*` examples now model a later minor as 1.4. The spec's cross-reference check reads the Where column
  of the decisions appendix (now `decisions/`), while the decision texts keep the section numbers of their own release;
  a second check verifies every `spec <N.N>` and `Annex <X><n>` reference in the annexes, `approaches/` and the READMEs.
- **Approaches.** `approaches/checker.md` is a conformance tool that tests the spec: `L1.code-names` and the 1.3
  halves of the registry and warning checks; the 1.2 rows that 1.3 made recommendations are advisories for a 1.3
  claim. `approaches/migration.md` §8: from 1.2 to 1.3, with canon's registry as the worked example of renaming codes
  and the 1.2 to 1.3 section map. `approaches/rust.md` and `approaches/typescript.md`: derive exit and retryability
  from the condition.

## 1.2.1 (2026-11-02)

A patch (15.1): examples, approaches and checker rows from implementer feedback. No member, option, rule strength or
document kind is added; `meta.contractVersion` stays `"1.2"`, and a tool that conformed to 1.2.0 still conforms
([D35](decisions/D35-patch-1-2-1.md)).

- **Plan digest test vectors (12.6, `examples/plan-digest/`).** Nine plan documents with their RFC 8785 canonical
  text and `sha256:` digest, for 12.6's recommended form: number spellings (`1.0`, `1e2`, negative zero, exponent
  forms, the extreme doubles), string escapes and non-ASCII text, key order by UTF-16 code units, nesting and empty
  containers, a plan shaped like a destructive preview's, and integers beyond ±(2^53-1) written as strings (10.7.5).
  `examples/README.md` says why such integers go in as strings and that a plan holds only valid Unicode (a lone
  surrogate is escaped or encoded by the tool first). Expected values come from two independent JCS implementations
  checked against RFC 8785's examples; `scripts/validate.sh` recomputes them with `scripts/plan-digest.ts`. 12.6
  says, informatively, that the vectors exist. They bind no tool that computes its digest another way.
- **Checker (`approaches/checker.md` §5).** Fixture key `notRun`: commands that do not end on their own (one that
  serves until signalled, with an `effectNote` saying so). The checker runs each once with `--json`, reads its first
  JSON document, confirms it is still running and signals it; that document goes to the envelope checks and
  L1.output-data. A listed command that exits on its own within the timeout is a fixture error. Its other runs that
  would succeed are skipped (examples, `next` entries, in-range domain values, the L2.effects run, further `ok`
  entries and its `paged`, `fields` and `preview` entries) and reported; its generated refusals still run; a check
  left with no run is `unprovided`. A listed command missing
  from `schema` or without an `effectNote`, or the `probe`, is a fixture error. Seeded rows.
- **Rust (`approaches/rust.md` §5).** Which schemars view generates an output schema: the serialize view with
  `skip_serializing_if` on every `Option`, or the deserialize view for a pass-through record, never mixed in one
  output.
- **Migration (`approaches/migration.md`).** A `read` command may keep the cache or audit line its `effectNote`
  names, written once the command has run (exit 0 or 1), never on a refusal, a preview or `--dry-run` (12.1, 12.2);
  it need not become a `write`. canon's `dashboard` stays a report command that prints one envelope and then serves
  until signalled, listed in the fixture's `notRun`; it is not a stream (1.2, 8.4).

## 1.2.0 (2026-11-02)

A minor (15.1) from implementer feedback. It adds no member, option, document kind or enum value. Its new rules
bind only a tool that declares `meta.contractVersion` `"1.2"`; a tool that declares 1.1 or 1.0 stays conforming
without a change (10.13 rule 16; 15.1's MINOR row now names the declaration of the minor as what such rules
govern), and nothing a 1.1 caller that reads the tool's self-description relied on changes (15.10).

- **Cursor binding (6.9, [D32](decisions/D32-paging-and-selection.md)).** In a 1.2 tool a cursor is bound to every argument except the reserved options that
  never change the result set, `--json`, `--limit`, `--all`, `--cursor` and `--fields`. An argument given
  explicitly with its default value is given, except a switch given `false` or a count given `0`, which are absent
  (10.7.2). A value taken from an `env` variable is bound too, though it is not given. The next-page `next` carries
  exactly the arguments the invocation gave explicitly (an `--input -` document re-expressed as 12.5 says), never a
  default or an `env` value, so it continues in the same environment. The one relaxation, continuing a page after
  `--all` or `--json` changed, keeps the result set, so callers already handle it (15.1, 15.10).
  `approaches/typescript.md` §3.8: the 1.2 digest and next-page entry.
- **`--fields` without `--json` (6.10, [D32](decisions/D32-paging-and-selection.md)).** A 1.2 tool parses and validates `--fields` the same in both modes;
  what it does to text is the tool's.
- **Flag-only paging and selection (9.8, 11.6, 10.13 rule 8, [D32](decisions/D32-paging-and-selection.md)).** In a 1.2 tool `limit`, `cursor`, `all` and
  `fields` are flag-only, like `json`, `input`, `commit` and `plan-digest`.
- **Order of the stateless checks (11.7 step 6, [D32](decisions/D32-paging-and-selection.md)).** In a 1.2 tool argv parse failures come first, the one at the
  earliest argv position among several; then `required`, domains, constraints and validators, in that order:
  operands in order and then options in declaration order for `required` and domains, declaration order for
  constraints and validators. The first failure answers.
- **A constraint's argument at fault (10.8.1, [D32](decisions/D32-paging-and-selection.md)).** In a 1.2 document `field` names: for `requires` the first
  missing `then` name; for `forbids` the first given `then` name; for `atMostOne`, and `exactlyOne` with several
  given, the first given name; for `atLeastOne`, and `exactlyOne` with none given, the first name. For every minor,
  "first" follows the rule's own order, never argv's.
- **`STOPPED_MIDWAY` (7.2.1, 7.2.3, 8.3.2, 10.13 rule 14, [D33](decisions/D33-stopped-midway.md)).** A reserved code (exit 1, not retryable) for a
  command that works in steps and stops after a step made effects, because a later step meets what the command
  refuses before its work; `reason` is that refusal's code alone (its own reason is not carried), `meta.next`
  SHOULD read what was done. SHOULD for a 1.2 tool, so a tool with a code of its own stays conforming; a 1.2 tool
  that registers the name gives it that exit, retryability and meaning, which hold only in a document that declares
  1.2 (in an earlier document the code is the tool's own). `BATCH_INCOMPLETE` stays the batch's code; a stopped item
  is `failed` with `STOPPED_MIDWAY`. Reserved reason `PLAN_STALE` for a commit that detects a changed plan between
  effects (12.7).
- **Wording a patch could carry ([D34](decisions/D34-patch-wording-1-2.md)).** A check that reads an option's `env` value is a validator; a configured
  role is a precondition (10.8.1). Rules stated for a document or tool that declares 1.1 now say "1.1 or later"
  (6.10, 7.1.2, 7.5.2, 11.2), as rule 16 already read them.
- **Approaches.** `typescript.md`: report schemas compare by meaning (Effect 4.1's `anyOf` nullable form and
  `Schema.Int`'s `maximum`); `defineCommand` decodes `{}` through every defaulted field at definition; the 1.2
  cursor digest and next-page entry. `migration.md` §7: moving from 1.1 to 1.2. The contract constants say `"1.2"`.
- **Checker (`approaches/checker.md`).** A fixture invocation listed to succeed and refused with a registered
  precondition code makes its checks `unprovided`, naming the code (§5); `unprovided` still fails the level. A
  refusal from a stateless step (a parse code, an `INPUT_*` code, a code declared on a constraint or a validator, or
  a code observed as a domain's refusal, since a domain declares none) is `fail`; at L0, with no command document,
  only the reserved stateless codes are known, and with no registry at all any other exit-2 code counts as a
  precondition. L1.walk names rule 3's `in` check on switches and counts. L2.input-pointer's omitted key is omitted
  from argv too. L2.input-conflict's same-value case uses other spellings (member order, `1.0`/`1`, `-0`/`0`). New
  L2.input-env: an `env` value applies only to an argument absent after the merge. L0.hint-form, L1.hint-command and
  L2.input-usage run for 1.1 or later. For a 1.2 claim: L1.grammar (four more flag-only options), L1.registry
  (`STOPPED_MIDWAY`), L1.paging (`--all` instead of `--limit` continues; an option other than a switch or count
  added at its default refuses; a changed `env` variable refuses; after `--input -` the next-page entry carries no
  default or `env` value and continues), L1.fields (`--fields` without `--json`), new L1.check-order (every pair of
  stages, two parse failures, two domains, constraint against validator), L2.input-refusals (paging keys in a
  document). A §8 obligation for `STOPPED_MIDWAY`. Seeded violations for each.
- **Checker changes that can fail a tool that passed the 1.1.2 checker, at its own claim.** L2.input-conflict's
  spelling variants, L2.input-env and L2.input-pointer's truly omitted key enforce 11.7 steps 3 and 5 and 11.8,
  which 1.0 already had. Every other new row runs only for a 1.2 claim, and the refused-invocation rule turns some
  `fail` results into `unprovided`, which still fails the level.
- **Examples and validator.** acme declares 1.2: its paging and selection options are flag-only, its registry
  reserves `STOPPED_MIDWAY` with the reason `ENVIRONMENT_FROZEN`, and `acme deploy start` stops part-way in
  `report-failure-acme-deploy-start-stopped-midway.json`. A new tool `tally` stays on 1.1 to show the 1.2 rules do
  not apply there; its own retryable `STOPPED_MIDWAY` is read by its registry entry (8.3.2). Caller documents of a
  later minor now declare `1.3`. `scripts/check.ts` knows minor 1.2 and applies rules 8 and 14 by the declared
  minor; invalid examples for each.

## 1.1.2 (2026-11-01)

A patch (15.1): wording, approaches and checker rows from implementer feedback and the round-12 notes. No member,
option, rule strength or document kind is added; `meta.contractVersion` stays `"1.1"`, and a tool that conformed to
1.1.1 still conforms ([D31](decisions/D31-patch-1-1-2.md)). Which arguments bind a cursor is unchanged and left for 1.2.0.

- **Stated where it could be read two ways.** A caller pages with the `next` entry's arguments, changing at most `--limit` and `--fields` (6.9).
  `--all` asks for every remaining item, a `--limit` without a bound (9.8). A batch input selects the batch output,
  so `--fields` on argv is read against its `fields` and refuses with `USAGE` when it declares none; those paths are
  paths into the batch report, so a single-item `--fields` value does not carry over, and a batch schema written as
  `allOf` `batch-report.schema.json` declares no `fields` (6.10). A lone `--commit` or `--plan-digest` may also
  refuse with the `code` of the `requires` rule that states the pair (12.7, 10.8.1). 12.7's closing sentence: a
  tool that recomputes its plan is not affected by the refusal, whether it detects changes per effect, holds a
  lock, or needs neither.
- **Checker (`approaches/checker.md`).** Fixture key `prepare`: argv arrays of any program, run without a shell,
  once, in the template directory before `setup`, with the fixture's `env`; a failing step, or one that runs the
  binary under test, is a fixture error, not a tool failure, and the report lists every step; the effects baseline
  is taken after `prepare` and `setup`; the tool's own state is still built by `setup`. A failing `setup` step is a
  fixture error too (it was undefined). L1.validators runs without `prepare` too (an empty directory). At L0, an
  answer to `--cursor x` that is neither the unknown-option refusal nor `CURSOR_INVALID` is read as paging. An
  advisory whose subject the run never met is `unsupported` at any level (§2 now says so; L0.usage-hint already
  did). With `from-schema` and no `schema --errors`, only L0.ok-exit is `unprovided` (L0.registry does not run).
  L2.destructive-half accepts the `requires` rule's `code`.
- **TypeScript (`approaches/typescript.md` §3.8).** The cursor digest adds the flag-only options the invocation
  gave (`--json`, a tool's own such as a repository or role option), which the 11.7 step 6 argument object leaves
  out but 6.9 binds.
- **Checker change that can fail a tool that passed the 1.1.1 checker.** An L0 command that answers `--cursor x`
  with exit 0, or refuses it with a code other than L0.unknown-option's and `CURSOR_INVALID`, had no defined result
  and is now read as paging, so without a `paged` entry or an observed `nextCursor` L0.page is `unprovided`. Such an
  answer already breaks 6.9 (a paging command refuses a foreign cursor with `CURSOR_INVALID`), or 9.9 and 7.2.2 (an
  unknown option refuses, with one code per situation); add a `paged` entry, or answer as those sections say.
- **Validator (`scripts/check.ts`).** The cross-reference check reads `1.x.y` as a contract version, not a section
  (section 1 has no third level); a bare patch version in the prose passed before only when one started a line.

## 1.1.1 (2026-11-01)

A patch (15.1): wording, the schema pattern of `meta.contractVersion`, approaches and checker rows, from implementer
feedback. No member, option, rule strength or document kind is added; `meta.contractVersion` stays `"1.1"`, and a
tool that conformed to 1.1.0 still conforms ([D30](decisions/D30-patch-1-1-1.md)).

- **Schema.** `meta.contractVersion` (and a stream start line's) matches `^1\.[1-9][0-9]*$`: `"1.0"` is never
  written, as 6.6 already said (absent means 1.0). New invalid example
  `stream-acme-build-start-contract-version-1-0.ndjson`.
- **Stated where it was missed.** Validators run for every invocation, with or without `--input`, before any
  precondition or state read (10.8.3). Field selection is per output; a single union-shaped output offers no
  `--fields` (6.10). A switch's `default` is always `false`; `defaultNote` says when configuration turns it on
  (10.7.3). `schema`'s unknown path omits an empty `expected`, and its `field`, when present, is `command`; its
  path/`--errors`/… exclusion is an `atMostOne` rule of `schema`'s own document, with `field` as for any
  `atMostOne` (10.1.2). Previews and `--dry-run` make no effect whatever their exit (12.2). When another system
  makes the effects and computes the digest, the tool passes it through (12.6). A commit whose digest only that
  system can recompute, when it cannot, is refused with the tool's own exit-2 code, not `PLAN_STALE`; a tool that
  recomputes the plan itself and detects changes per effect is unaffected. `USAGE` there includes its registered
  finer replacement (12.7). A fixture registry taken from the tool pins nothing (17.3).
- **Checker (`approaches/checker.md`).** `USAGE` in any row accepts its registered finer replacement (7.2.2).
  Fixture key `commands.<id>.paged` for L0.page and L1.paging; from L1 the command documents (`--cursor`) say which
  commands page, at L0 observation of the listed commands does, and leaving a command out of the fixture never
  makes paging `unsupported`. `"registry": "from-schema"` (errors and warnings; `unprovided` when the tool offers
  no `schema --errors`). New L1.hint-command, an advisory (S) in 1.1.1: command words, option names and grammar,
  not placeholder values; L0.hint-form keeps the split. Scope of L0.no-prompt (`/dev/tty`, a §8 obligation; 5.5
  still forbids the prompt), L0.contract-version (every JSON document), L0.usage-hint (`unsupported` without a
  field-less `USAGE`), L0.global-on-group (`unprovided` vs `unsupported`), L0.registry (`--error` with a
  warning-only code). Seeded violations for each.
- **Checker changes that can fail a tool that passed the 1.1.0 checker.** Each checks a rule 1.1.0 already had:
  - *L1.validators runs without `setup`*: 10.8.1 and 11.7 step 6 already put validators before any state read.
    A tool whose validator answers a precondition code in an empty directory must move the check before it reads
    state.
  - *L0.page and L1.paging are `unprovided` for a paging command with no `paged` entry and no observed
    `nextCursor`* (6.9): add a `paged` invocation for each paging command.
  - L1.hint-command enforces 7.1.2 but stays an advisory in 1.1.1, as its clause in L0.hint-form was in 1.1.0, so
    it fails no tool in this patch.
- **TypeScript (`approaches/typescript.md`).** The constraint member `then` makes records thenable; keep them under
  another field name and map at emission.

## 1.1.0 (2026-11-01)

Optional additions and SHOULD/MAY rules from implementer feedback from two early adopters, and a fix to how the
contract is versioned. A tool that conformed to 1.0.0 still conforms, as a 1.0 tool; a tool that uses anything new
declares `meta.contractVersion: "1.1"`.

- **Versioning (15, [D20](decisions/D20-versions.md)).** Versions are `MAJOR.MINOR.PATCH`, with three change classes (15.1). Callers ignore
  unknown members in every object the contract defines, not only in reports, and do not reject a document for an
  unknown enum value (15.6). A tool declares the minor it implements in `meta.contractVersion` and emits only what
  that minor defines (15.7, 10.13 rule 16). The schemas stay closed for tools; callers read them open; members added
  after 1.0 carry `"x-atip-since": "1.1"` (15.8). **This release breaks 1.0.0's promise once:** a 1.0 caller that
  validated output against the closed 1.0 schemas rejects the new members, and a warning code may live only in the
  new warning registry. The exception and its reason are in 15.9; it is not repeated in a later 1.x.
- **Reasons (7.1, 7.2.3, 7.6, [D21](decisions/D21-error-reasons.md)).** `error.reason`, an optional sub-reason registered under its code in
  `reasons: [{reason, meaning, fix}]`; reserved reason names for `INPUT_INVALID`, `INPUT_TOO_LARGE` and
  `CURSOR_INVALID`.
- **Warning registry (7.5, [D22](decisions/D22-warning-registry.md)).** `schema --warnings` and `schema --warning <CODE>`, entries `{code, meaning,
  fix}`; new `data.kind` values `warnings` and `warning`; `schema/warning-entry.schema.json`.
- **Field paths (6.10, [D23](decisions/D23-field-path-brackets.md)).** Bracketed keys for member names that are not identifiers
  (`attributes["http.status-code"]`); keys of a declared map are selectable.
- **New SHOULD and MAY rules ([D25](decisions/D25-should-and-may-rules.md)).** An L0 tool SHOULD offer `schema --errors` (7.3.4), and the checker compares it
  with the fixture (17.3); tool-wide options SHOULD be accepted after group words (9.13); a write whose failure
  point cannot be shown to precede the work MAY report it with its during-the-work code (8.3.1).
- **Clarifications ([D26](decisions/D26-clarifications.md)).** `USAGE` SHOULD carry `field` (7.1.3); hint forms (7.1.2); text-mode stdout for refusals
  and exit 1 (5.3); `--input` given twice or without a value is `USAGE` (11.2); stage names of precondition and
  during-the-work codes (8.3); a code with two exits is split (7.3.2); a batch report is its own output (6.6);
  signals as a wait status or a launcher's 128+n (8.4); a report may keep its own paging members (6.9).
- **Declined ([D24](decisions/D24-no-json-member.md)).** No per-command member saying whether a command accepts `--json`: `options` already says it.
- **A 1.0 tool is untouched.** The rules that are meanings rather than members apply only to a tool that declares
  1.1: map keys and map cut nodes (6.10), command-line hints (7.1.2), `--input` twice as `USAGE` (11.2); dual
  warning/error registration applies only to a tool with a warning registry (7.5.3). A second synthetic tool,
  `ledger`, stays on 1.0 in the examples to show it.
- **Callers keep what they understand.** A caller leaves out an argument, output, tree entry or batch item of an
  unknown variant, drops the completeness rules its view can then no longer meet, and never rejects a document for
  what it left out; a listed member that is not a string is still a wrong type (15.6, 15.8, [D28](decisions/D28-caller-view.md)).
- **Every listed value has a caller treatment.** One table in 15.6 covers every string member whose values the
  contract lists (kinds, effect, idempotency, level, valueType, constraint rule, input option, domain keywords and
  types, output kind, batch status, stream line type): leave it out, use the most cautious known value, the part is
  unusable, or (another major) refuse. `scripts/check.ts` fails when a schema lists values without a row ([D29](decisions/D29-unknown-values.md)).
- **Map keys with NUL** are not selectable, since argv cannot carry them (6.10, [D28](decisions/D28-caller-view.md)).
- **Examples and validator.** The synthetic tool `acme` now declares 1.1: registry reasons, a warning registry,
  map and escaped field paths. `examples/caller-*.json` are documents of a later minor that a caller must read;
  `scripts/check.ts` validates them against the schemas read open and checks every tool document against the
  minor it declares.

## 1.0.0 (2026-10-30)

First version of ATIP, the Agent Terminal Invocation Protocol (`atip/1`): a contract for command-line tools whose
main callers are coding agents, built with Rust/clap or TypeScript/Effect 4 and checked against their built binaries.
A tool claims a conformance level per release: L0 covers output, errors and exits; L1 adds the grammar and the
`schema` self-description; L2 adds whole-command JSON input, destructive-command safety, long-running work,
streams and the guide. The normative text is `spec/atip-1.md`; the JSON Schemas in `schema/` are normative for
every wire shape.

- **Output.** Text by default, one JSON document on stdout with `--json`, nothing on stderr in JSON mode. Neither a
  TTY nor an environment variable changes the output kind.
- **Envelope.** `{ok, data, meta}` on success and `{ok, error, meta}` on failure, in camelCase with no `null`
  members. `meta` names the contract, tool, version, command and output, plus paging (`--limit`, `--cursor`,
  `meta.page`), field selection (`--fields`, with projection that always validates) and literal `next` steps.
- **Errors.** Each error has a `code` (UPPER_SNAKE), a `message` and `retryable`, and may add `hint`, `field`,
  `expected`, `received`, `suggestions` and `details`. Every tool has one registry
  `{code, exit, retryable, meaning, fix}`, and twelve codes are reserved for situations every tool shares.
- **Exits.** 0 is success. 1 means the command ran and its answer is negative or incomplete. 2 means the command
  refused to run, and a refusal changes nothing. A code's exit lives only in the registry.
- **Grammar.** Noun-verb paths, no runnable groups, the primary object as an operand, other ids as bare-noun options
  (`--change`), a fixed argv syntax (`--name=value`, `--`), reserved option names, and no aliases across a cutover.
- **Self-description.** `<tool> schema [path...] --json` answers with a tree, group, command, errors or error
  document. It works with no repository, configuration, network or state. A command document gives typed operands
  and options (`valueType`, typed defaults, interoperable `domain`s, I-Regexp patterns that read the same in
  ECMAScript and Rust), constraints between arguments, stateless validators with witnesses, error codes, output
  and event schemas, and runnable examples.
- **Numbers.** Integers lie within ±(2^53-1) and are never rounded; `number` is binary64.
- **JSON input.** `--input <JSON|FILE|->` carries one command's arguments, or a batch where a command declares it.
  It is processed in a fixed order: read, fragment validation, conflict check against argv, merge, defaults, then
  validation of the argument object with no state read. Errors point at the document with JSON pointers.
- **Batches.** A batch runs every state-free check first, then executes item by item. If it stops part-way, the
  failure is `BATCH_INCOMPLETE` with a per-item report.
- **Destructive commands.** They preview by default, act only with `--commit --plan-digest <DIGEST>`, and refuse a
  stale plan with `PLAN_STALE`. Previews and refusals write nothing, logs and telemetry included.
- **Long-running work and streams.** An `async` command's exit 0 means the work was accepted, not done. Operation
  keys (`--operation`) make repeats safe, including when the first attempt's outcome is unknown. Streams are NDJSON
  with `start`, `event` and `end` lines.
- **Guide.** The guide ships in the binary: `<tool> skills show [NAME]`.
- **Versioning.** A change that breaks a conforming tool or caller is `atip/2`. A 1.x only clarifies text, corrects
  examples and checks, or adds examples (spec 15.1).
- **Conformance.** A shared black-box checker (`approaches/checker.md`) runs each level's MUST checks against a
  built binary. The obligations the checker cannot see from outside belong to the tool's own tests.
  `scripts/validate.sh` checks the examples, the rules beyond JSON Schema and the cross-engine pattern record.
