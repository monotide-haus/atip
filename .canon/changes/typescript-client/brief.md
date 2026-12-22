---
touches: []
waive:
  - rule: prose.code-citation
    section: detail
    reason: "Error codes, export names and HTTP terms are the contract terms a caller writes."
  - rule: prose.code-citation
    section: acceptance
    reason: "Error codes, export names and HTTP terms are the contract terms a caller writes."
  - rule: prose.code-citation
    section: questions
    reason: "Error codes, export names and HTTP terms are the contract terms a caller writes."
  - rule: prose.length
    section: detail
    reason: "The request asks for five choices to be settled here, each with its cost and its measurement."
  - rule: prose.length
    section: acceptance
    reason: "Each flow has a passing and a failing case."
  - rule: prose.length
    section: questions
    reason: "Each assumption is a choice the request left open, stated once."
  - rule: prose.length
    section: brief
    reason: "The request asks for five choices to be settled here, each with its cost and its measurement."
---

# Generate a typed TypeScript client from what an atip/2 server serves

Source: issue monotide-haus/atip#195; ATIP-0052, ATIP-0037, ATIP-0022; the change `schema-from-code`. Source lines are those of commit 67bc35b (`@monotide/atip` 0.8.0).

## Intent

An atip/2 server describes every operation it has, but `@monotide/atip` gives a TypeScript caller no client for it. A team that calls such a server writes a generator by hand. A server of ours has one: 872 lines, of which only a few concern that server.

That generator goes wrong where the contract is particular. Run on the reference tool of this repository, its client answers a stream with `undefined` as a success. It sends `fields` in a form the server refuses, and lets the id `..` change the path to `/v1/`. No error it reports is typed by operation, because the OpenAPI document names no error code.

## Desired outcome

==**One command reads a running atip/2 server, or a file saved from it, and writes one TypeScript file with a typed function for every operation.**==

- A call answers either the data or one failure. The failure's `code` is one of the operation's own codes, a core code, or a failure of the client itself, and a `switch` over it can be checked for completeness.
- The caller needs neither the server's source nor its language. A server written in Rust is served the same way.
- The client runs in a browser, in Node, in Bun and on a Lynx background thread, without `effect` or `zod` in its bundle.
- `--check` fails when the committed file no longer matches the server.
- The server of ours deletes its generator.

## User flow

==**An author generates the client once, calls it like any typed function, and lets CI say when it is out of date.**==

- **F1:** An app author has a server's address → runs `atip-client generate` → gets one TypeScript file.
- **F2:** An author keeps server and app in one repository → reads the catalog from the server's handler in memory → generates without a network.
- **F3:** A server changes an operation → CI runs `generate --check` → sees the client named as out of date.
- **F4:** An app author calls `client.members.get({ id })` → awaits it → gets the data with its `meta`, or one failure.
- **F5:** An app author switches over the failure's `code` → the compiler names a case that is missing → handles it.
- **F6:** An app author changes something → gives a key, or previews and then commits → the change happens once, as previewed.
- **F7:** An app author reads a long list → iterates over its pages → gets every page or the failure that ended it.
- **F8:** An app author calls a stream operation → iterates over its events → reads how the stream ended.
- **F9:** An author's app runs outside a browser, or uses Effect → passes its own `fetch` or wraps the call → uses the same client.
- **F10:** The team with its own generator → generates with the command and moves its callers → deletes the generator.

## Step detail

### F1 The choices, and the file a caller gets

==**A generated file over one small shared runtime, made from what the server serves, with failures returned as typed values.**==

| Choice | Recommended | What it costs |
|---|---|---|
| Generated file, or types inferred from the declared operations | a generated file | a file to commit and to regenerate (F3) |
| Input | `openapi.json` and the operation documents, both as the server serves them | one request per operation, unless a saved file is used |
| Failures | returned, never thrown | the compiler stops a caller who uses `data` without looking at `ok`; it does not stop one who ignores the whole answer, so the client reports every failure to one observer (F5) |
| `effect` in the client | none | a caller on Effect writes a wrapper of a few lines (F9) |
| Where the runtime lives | in the package, as `@monotide/atip/client` | the app installs `@monotide/atip`, which brings `zod` and `effect` to the disk, not to the bundle |

**Why a generated file.** Inference needs the server's TypeScript types, and three facts rule it out:

- `defineTool` returns a `Tool` without type parameters, and takes its operations as `AnyOperation`, so the types of the operations are gone. They would have to be carried through the whole package.
- A server in Rust, or in a repository the app cannot read, has no types to infer from.
- A route needs facts at run time: the parent collection, the effect, which arguments go in the URL. The app would import them from the server's code.

Two ways for one thing are not offered: a team with both sides in one repository generates too (F2).

**The input.** `GET {base}/{surface}/openapi.json` gives the routes, the arguments and the data types; ATIP-0052 makes it the view for generating clients. It lacks the codes: `error.code` is a plain string, and an operation object lists none. For the reference tool, none of its 29 registered codes appears in `paths`.

The operation document that `schema` answers has them in `errors`, so the generator reads one for each operation: 26 requests for 25 operations. To these it adds the implied codes of ATIP-0022 5.2, without the two that exist only on the CLI.

Two other inputs were set aside:

- **The OpenAPI document with the codes added.** One request would be enough. But every served document would differ from the derivation, which ATIP-0052 counted as a major revision before. It also needs the Rust crate, the checker and every server to move first.
- **The tool declaration.** It works only in TypeScript, and only beside the server's code.

**The command** `atip-client` is a `bin` of `@monotide/atip`, built with the package's own `runCli`:

| Command | Does |
|---|---|
| `atip-client generate <source> --out <file>` | writes the client; `<source>` is `https://host/base/v1` or a saved file |
| the same with `--check` | writes nothing and compares (F3) |
| `atip-client pull <url> --out <file>` | saves `{"openapi": …, "operations": […]}`, for a caller whose CI cannot reach the server |

`--credential-env <NAME>` names the environment variable that holds the `Authorization` value, so no secret stands on a command line.

**The file** holds, for the reference tool:

```ts
export type MembersGetInput = { readonly id: string; /* … */ };
export type MembersGetCode = "MEMBER_NOT_FOUND" | "INPUT_INVALID" /* … */;
export interface Client {
  readonly members: {
    /** Show one member by id */
    get(input: MembersGetInput, options?: CallOptions): Promise<Answer<MembersGetMember, MembersGetCode>>;
  };
  build(input?: BuildInput, options?: CallOptions): Promise<StreamAnswer<BuildEvent, BuildReport, BuildCode>>;
}
export const createClient = (options: ClientOptions): Client => /* a table of routes */;
```

- **Names:** the operation id, with each kebab-case word in camel case: `work-items.get` is `client.workItems.get`. A read has one function, although the document lists it twice, as `x` and `x.get`.
- **Types** come from the document's schemas: what goes over the wire, so a date is a string. Constraints a type cannot state, such as `pattern`, are left to the server. `not: {}` is `never`.
- **Unknown values:** a union the document marks with an arm `Unknown` (ATIP-0052 1.1) is typed without it, because that arm would stop `kind` from telling the others apart. At run time such a value arrives as it is; nothing fails.
- **Selectable members:** where an output declares `fields`, the document makes the members that can be cut optional. The type does the same, also in a call that selects nothing.

The generator prints text and needs no TypeScript compiler. The file imports only `@monotide/atip/client`.

**Prior art**, read at the source and run on the reference tool's OpenAPI document (25 operations, 30 operation objects, 12 of them `query`, one stream):

| Project | Form | `QUERY` | `itemSchema` stream | Errors | Runtime, minified and gzipped | Drift check |
|---|---|---|---|---|---|---|
| `@effect/openapi-generator` 4.2.1 | generated, on Effect | yes | no: it reads `schema`, and in `httpapi` form skips the operation | by status, not by code | 65,200 B with `HttpApiClient` | none |
| `HttpApiClient` of effect 4.2.1 | inferred from the declared API | yes | its own stream schemas | typed, in the error channel | 65,200 B | not needed |
| openapi-typescript 7.13.0, openapi-fetch 0.17.0 | generated types, small runtime | no: the operations are missing | typed `unknown` | by status, returned | 2,623 B | `--check` |
| Hey API 0.99.0 | generated, runtime copied into the app | no: 18 of 30 objects remain | typed `unknown` | by status, returned or thrown | 3,898 B | none |
| orval 8.55.0 | generated functions | yes | typed | by status, returned | 5,190 B, all operations | none |
| Connect-ES 2.4.2 | generated descriptors, shared runtime | not applicable | its own protocol; `AsyncIterable` | one class, sixteen fixed codes, thrown | 36,240 B | none in the runtime |
| tRPC 11.37.2 | inferred from the router's type | no | its own protocol | one class, thrown | 6,366 B | not needed |
| oRPC 1.17.4 | inferred from a contract | no | its own protocol | typed when declared; `safe` returns them | 9,029 B | not needed |

- **Taken:** the split of Connect-ES, a generated table over one shared runtime with a replaceable transport. The returned failure of openapi-fetch and of oRPC's `safe`. The `--check` of openapi-typescript.
- **Left:** a runtime copied into each app, as a fix would reach an app only when it regenerates. Inference, for the reasons above.
- **Why not orval,** which reads the most: for an operation with `fields` its client drops every query argument without a word, so `cursor` and `limit` are lost too. It sent the id `..` as `/v1/`. A stream cut before its end looked complete. No code is typed.
- Effect's generator stopped with an error on the reference tool's own schemas, at an `enum` of objects and then at `not`; it ran once both were removed. openapi-typescript and Hey API do not start with TypeScript 7, which this repository uses.

Source: packages/atip/src/openapi.ts:100-109, 216-231 and 344-389, packages/atip/src/tool.ts:53-77, packages/atip/src/catalog.ts:78-80 and 260-280, ATIP-0022 1.1 and 5.2, ATIP-0052 1.1

### F2 A server in the same repository

`@monotide/atip/generate` exports the two halves of the command:

- `readCatalog({ url, fetch?, headers? })` reads the server and returns what `pull` saves;
- `clientSource(catalog)` returns the text of the client.

`fetchHandler` returns a function from a `Request` to a `Response`. A script passes it as `fetch`, so the catalog is read in memory, by the same requests as over a network. There is no second path for a TypeScript tool, and no difference between what the server serves and what the client is made from.

A deployment may leave out operations the caller may not see (ATIP-0022 2.1). If `openapi.json` lists an operation for which `schema` gives no document, reading stops with the operation's name; the author gives a credential that sees it.

Source: packages/atip/src/http.ts:256-259 and 680-683

### F3 Deterministic output and `--check`

The same catalog gives the same bytes: operations and types are sorted by name, and the file carries no time, no tool version and no generator version. A server release that changes no operation changes no byte. The text is final as printed; no formatter runs, so the author leaves the file out of their formatter.

| Outcome | Exit | Code |
|---|---|---|
| written, or equal under `--check` | 0 | |
| `--check`: the file differs or is missing | 1 | `CLIENT_FAILED`, naming the file and the operations that were added, removed or changed |
| the server cannot be reached | 2 | `SERVER_UNAVAILABLE` |
| the server asks for a credential | 2 | `CREDENTIAL_REQUIRED` |
| the source is no atip/2 catalog, a `$ref` leads nowhere, or two operations get one name | 2 | `CATALOG_INVALID`, naming the operation |

Two ids can meet in one name, as `a-1.get` and `a1.get` do; the generator refuses both and never numbers them. It also refuses a root operation `then`, since `await` would take the client for a promise. A refusal leaves the file as it was.

Against a URL, `--check` compares the client with the server that runs. Against a saved file, it compares it with the last `pull`.

Source: packages/atip/src/operation.ts:31-35, ATIP-0002 2.2

### F4 One call

`createClient({ baseUrl, headers?, fetch?, onFailure? })` makes the client. `baseUrl` is the address before `/v1`.

- **Arguments** are one object, with the names of the operation's input document. The client puts each where ATIP-0037 3 wants it: path, query string, header or body.
- **`GET` or `QUERY`:** a read without body arguments goes as `GET`, any other as `QUERY` (ATIP-0037 2.1). The caller does not choose.
- **Credentials:** `headers` is an object, or a function called before each request, so a renewed token is used at once. The client sets `content-type` and `idempotency-key` itself, and these two win. Cookies are a matter of the caller's `fetch`.
- **Options of a call** are `signal` and `headers`.
- **No repeat, no timeout:** the client sends each call once. Whether to repeat depends on the operation, and the failure says so (F5).

The answer is the envelope of the contract, not only its data, because `meta` holds the next cursor, the accepted work and the warnings:

```ts
type Answer<Data, Code> =
  | { ok: true; data: Data; meta: Meta }
  | { ok: false; error: OperationError<Code>; data?: Json; meta: Meta }
  | { ok: false; error: ClientError; meta?: Meta };
```

The client checks the envelope, not the data: `meta.contract` is `atip/2`, and a failure has a `code`. Unknown members pass (ATIP-0005 1.1). The cost is that a server which breaks its own output schema is not caught here. Validating would put a schema library into the bundle; zod alone is 23,175 B gzipped.

**The path.** ATIP-0037 4 asks a client to refuse an `id` or `parent` that cannot travel in a path. That is one outside the pattern, `.`, `..`, or the verb of an action on that collection. The client then sends nothing. Without this check `members.delete` with `..` was sent as `DELETE /v1/`.

Source: packages/atip/src/steps.ts:69-104, packages/atip/src/routes.ts:236-281, packages/atip/src/http.ts:811-852, ATIP-0037 2 to 4

### F5 The failure

`error.code` tells all failures apart. Codes of the server are in capitals, codes of the client in small letters, so the two never meet.

| `code` | When | `refused` |
|---|---|---|
| a code of the operation, or an implied core code | the server answered it; `reason`, `field`, `hint` and the rest are as sent | as sent |
| `unlisted` | the server answered a code the operation does not list; `answered` holds it | as sent |
| `unsent` | nothing was sent: an id that cannot travel in a path, a malformed key, a `headers` function that threw | `true` |
| `network` | `fetch` failed | `false` |
| `aborted` | the caller's `signal` ended the call | `false` |
| `foreign` | an answer that is no atip/2 envelope, such as a proxy's page; `status` holds its status | `false` |
| `cut` | a stream stopped before its `end` (ATIP-0045 1.2) | `false` |

- **`refused`** keeps its meaning: `true` says that nothing changed. After `network`, `aborted`, `foreign` and `cut` the client cannot know, so it says `false`.
- **`retryable`** of `network`, `foreign` and `cut` is `true` only where a repeat is safe: a read, an operation declared `replay-safe`, or a call with an `idempotencyKey`. A failed connection during any other write is not marked as repeatable.
- **`unlisted`** is needed. A tool's `authorize` may refuse with any registered code, listed or not, and a newer server may have new ones. ATIP-0005 1.1 forbids failing on them. Without this case the type would promise what the server does not.
- **The promise never rejects.** A bug in the caller's own `fetch` or `headers` arrives as `network` or `unsent`, with the thrown value in `cause`.

**A failure nobody looks at.** A caller may await a call and ignore its answer, and no compiler says so. `onFailure` in the options of `createClient` is therefore called once for each failed answer, with the operation's id and the failure:

```ts
createClient({ baseUrl, onFailure: (operation, error) => log.warn(operation, error.code) });
```

- It observes and changes nothing. The caller gets the same answer with it or without it, so there is still one way to handle a failure.
- What it throws, or a promise it returns that rejects, does not reach the call.
- Each page of F7 is one answer. A stream is reported when its end is known: by `end()`, or by the loop that finds it cut.
- `aborted` is reported too; the app decides what it logs.

Source: packages/atip/src/core.ts:892-920, packages/atip/src/http.ts:619-631, packages/atip/src/codes.ts:11-58, ATIP-0002 1.2 and 2

### F6 Keys, preview and commit

- **Key:** `idempotencyKey` is an argument like any other, required where the operation requires it, and sent as a quoted `Idempotency-Key` header. The client never makes one: a key is worth something only if the caller still has it for the repeat.
- **Preview:** a destructive operation called without `commit` answers its plan, as the contract says. The type accepts `commit: true` only together with `planDigest`:

```ts
const plan = await client.members.purge({ team, before });
if (plan.ok && plan.data.planDigest !== undefined)
  await client.members.purge({ team, before, commit: true, planDigest: plan.data.planDigest });
```

A plan that changed in between is `PLAN_STALE`, one of the operation's codes. There is no helper that previews and commits in one step, since a person or a rule is to look in between.

Source: packages/atip/src/operation.ts:570-574, ATIP-0041 1, ATIP-0043 1, ATIP-0049 1

### F7 Pages

`pages(client.members.list, { team })`, exported by `@monotide/atip/client`, yields one answer for each page. It repeats the same arguments with the `nextCursor` of the page before, as a cursor is bound to them. It ends after the page without a cursor, or after the first failure, which it yields. A caller who wants one page calls the operation.

Source: ATIP-0028 1, ATIP-0014 2

### F8 Streams

A stream operation answers a failure if it refuses before it starts. Otherwise:

```ts
const build = await client.build({ verbose: 2 });
if (build.ok) {
  for await (const event of build.events) show(event.data);
  const end = await build.end(); // Answer<BuildReport, BuildCode>
}
```

- `events` yields `{ id?, data }` as each event arrives.
- `end()` reads what is left and answers the envelope of the `end` item. The HTTP status `200` says nothing about the outcome (ATIP-0050 1.2), so a build that failed is a failure here.
- A stream without an `end` item answers `cut`. A caller who leaves the loop cancels the request, and `end()` answers `aborted`.
- The client does not reconnect. No server of this repository reads `Last-Event-ID` today; a caller of one that does passes the header in the options of the call.

Source: packages/atip/src/http.ts:508-562, ATIP-0045 1, ATIP-0050 1

### F9 Runtimes, size and Effect

The runtime uses `fetch`, `encodeURIComponent`, `JSON` and promises, which a Lynx background thread has. It builds the URL as text and never parses one: Lynx has a `URL` that parses nothing. `TextDecoder` and a readable body are used for a stream where both exist; elsewhere the text is read whole, and the events come at its end.

`fetch` in the options is any function from a URL and `{ method, headers, body?, signal? }` to an object with `status` and `text()`. By default it is the `fetch` in scope when the call is made. Rules of one app, such as a fixed origin, a refusal of redirects or a deadline, belong in that function.

**`effect` stays out.** The package serves tools written with zod and with Effect, and an app that calls a server need use neither. Adding `HttpApiClient` alone costs 65,200 B gzipped, against 2,307 B for a trial client of all 25 operations. A caller on Effect gets the typed error channel from the returned union. The README holds this wrapper once, as one function that takes the call, and an app keeps one copy of it for all its calls:

```ts
const call = <Data, Code>(send: (options: CallOptions) => Promise<Answer<Data, Code>>) =>
  Effect.promise((signal) => send({ signal })).pipe(
    Effect.flatMap((a) => (a.ok ? Effect.succeed(a.data) : Effect.fail(a.error))),
  );
call((options) => client.members.get({ id }, options));
```

**Trial.** A throwaway version of the generator and the runtime was run against the reference tool. Its file passed the type check, with a complete `switch` and the wrong uses refused. Calls, failures, preview and commit, pages and the stream answered as described here.

The same calls passed where `URL`, `URLSearchParams`, `TextEncoder` and `TextDecoder` were missing. It was not run on a device.

Source: measured with `bun build --minify` 1.4.5 and `gzip -9`; packages/atip/package.json

### F10 The team that deletes its generator, and the release

Four parts of the generator concern the server of ours alone: an operation that is blocked while the app is offline, the name of the class, two paths and a comment. The rest fits any atip/2 server, apart from the faults named under Intent. It types 119 methods for 114 operations, since five reads appear twice.

| It deletes | It keeps, as its own rules |
|---|---|
| the generator (872 lines) and its tests | the guard around `fetch`: fixed origin, no redirects, deadlines (348 lines) |
| the generated class (5,934 lines), replaced by the new file | the URL parser that the guard needs, 27,458 B gzipped, which the client no longer imports |
| the decoding of error bodies and its five error classes for server codes | the buffer that resumes its session events (205 lines) |
| the script that writes the OpenAPI document, replaced by one that calls `readCatalog` | the block on approving while offline, which its app also checks before the call |

Its callers move in one change, without a layer that imitates the old class:

1. It raises `@monotide/atip` from 0.5 and works through the breaks of 0.6.0 to 0.8.0 and of the release this one follows.
2. `client.itemsGet(x)` becomes `client.items.get(x)`: at least 40 calls in 15 files.
3. A `catch` that tests for a server error's class becomes a test of `ok` and a `switch` over `code`: 23 such tests. Two more test for an error of the guard, which arrives as `network` with that error in `cause`. Where a call uses `data`, the compiler finds a failure that is not looked at.
4. At least 16 calls await the answer and ignore it. Today their failure is thrown; after the move it would be lost without a word, and the compiler does not see it. Each gets a test of `ok`, found by searching for a statement that is only an `await` of a client call. The app also gives `onFailure` its log, so that a call added later cannot fail unseen.
5. Its check runs `atip-client generate --check` in place of its own.

**Order.** This change is released after step 2 of `schema-from-code`, in the next minor. It needs two things from it:

- the package's schema module, written from the declarations. The types `Meta`, `Hint` and the error object in `@monotide/atip/client` are printed from it by the same generator, and `scripts/validate.sh` fails when they differ. No shape is written a second time by hand.
- the readonly document types. A type test holds the client's `Meta` and error equal to them.

The client cannot use those document types directly: their declarations import `effect`, which an app may not have. Work on F1 to F3 can start before, as no published schema changes. Its first step generates a client from the real catalog of the server of ours. What does not fit there changes this brief before more is built. The two changes edit the same README, changelog and export list, so they are not merged side by side.

| File | Change |
|---|---|
| `packages/atip/src/client/`, `packages/atip/src/generate/` | the runtime, the generator and the command |
| `packages/atip/package.json` | exports `./client` and `./generate`, `bin` `atip-client`, the version |
| `packages/atip/test/export-surface.json` | the two new entries; the package root is unchanged |
| `packages/atip/README.md`, `approaches/typescript.md`, `CHANGELOG.md` | how to generate, call and check |
| `decisions/` | a record of the generated file and of the input |

No specification changes, and neither does the Rust crate or the checker. Rollback before an app uses it is a release without the two exports; after that, the app keeps the version it has.

Source: packages/atip/src/wire.ts:14, packages/atip/src/index.ts:9; the changes `schema-from-code` and `undeclared-failures`

## Acceptance

==**Each flow has a passing case and a failing case, run by the package's tests against the reference tool.**==

| Flow | Passes | Failure case |
|---|---|---|
| F1 | the reference tool's client has 25 functions, one for each operation, and passes the type check without `effect`, `zod` or the DOM library's `URL`; a saved file and the running server give the same bytes | a source that is no atip/2 catalog, or a `$ref` that leads nowhere, exits 2 with `CATALOG_INVALID` and writes no file |
| F1, a Rust server | the client generated from the recorded documents of `examples/http` is the one of the TypeScript reference tool | an operation in `openapi.json` without a document is refused by name |
| F1, credential | a closed server is read with `--credential-env` | without it the command exits 2 with `CREDENTIAL_REQUIRED`; no output holds the value of the variable |
| F2 | `readCatalog` with `fetchHandler` as its `fetch` gives what the served tool gives | a handler that hides an operation from the caller stops the reading with its name |
| F3 | two runs give equal bytes; a new `toolVersion`, or another order of the declarations, changes none | one changed byte, a missing file, or a new argument exits 1 with `CLIENT_FAILED` and names the operation; `a-1.get` beside `a1.get`, and a root operation `then`, exit 2 |
| F4 | every request the client makes equals what `renderHttpStep` gives for the same step; `fields` with two paths is answered; a token renewed between two calls is used | the ids `..`, `.`, `a/b` and the verb of a collection action answer `unsent`, and `fetch` was not called |
| F4, types | an optional argument may be left out | a missing required argument, an unknown one and a wrong type fail the type check |
| F5 | every recorded HTTP refusal of `examples/http` for an operation of the catalog arrives with its code, reason and field; a `switch` over all codes leaves `never` | a code of another operation in the `switch` fails the type check; an unlisted code arrives as `unlisted` with `answered`; a proxy's page is `foreign`; a `fetch` that throws is `network`; none of them rejects |
| F5, observer | a call whose answer is not looked at reaches `onFailure` once, with its operation and code; a success never does | an `onFailure` that throws, or returns a promise that rejects, leaves the answer as it is and raises nothing |
| F5, repeat | `network` on a read, and on a write with a key, is `retryable` | on a write that is neither `replay-safe` nor keyed it is not |
| F6 | a repeat with the same key replays the first answer; a commit with the digest of the preview is carried out | `commit: true` without `planDigest` fails the type check; an old digest is `PLAN_STALE`; a key with a space is `unsent` |
| F7 | the members of the reference tool arrive on two pages, each once | a foreign cursor yields one `CURSOR_INVALID` and ends |
| F8 | the events of `build` arrive before the stream ends, and `end()` holds the report | a refusal before the start is an ordinary failure; a build that fails under status `200` is `BUILD_FAILED`; a stream without `end` is `cut`; leaving the loop cancels the request |
| F9 | the cases of F4 to F8 pass in a process without `URL`, `URLSearchParams`, `TextEncoder`, `TextDecoder`, `AbortSignal.any` and `AbortSignal.timeout` | an import of `effect` or `zod` in the bundle of the generated client, or a bundle above 4,096 B gzipped for the reference tool, fails the test |
| F10 | the client's `Meta` and error types equal the package's document types, and the package root exports the same names as before | a member added to the envelope's schema alone fails `scripts/validate.sh` until the client's types are written again |
| F10, the server of ours | its app passes its type check and tests with the generated client, on one device with Lynx too, and its generator is gone | an operation renamed on its server fails its check with the operation's name; a refused call whose data the app does not use still reaches its error handling |

## Questions and assumptions

No question needs an answer before the work starts.

- **Assumption:** failures are returned. Throwing would lose the types, as a `catch` has none, and offering both would give each app two styles. The price is the ignored answer, which `onFailure` makes visible.
- **Assumption:** functions are grouped by collection, as the ids are, and all of them are in the bundle. A trial needs about 85 B for each operation, minified; functions exported one by one would save that and give up `client.members`.
- **Assumption:** the app may install `@monotide/atip` for its runtime. A separate package would keep `zod` and `effect` off its disk, and would add a second version to release and to match with the generated file.
- **Assumption:** members that `fields` can cut are optional even where the call selects nothing. Two types for each such output would be exact; five of the reference tool's own operations would gain from it, and none of the server of ours, which declares no `fields`.
- **Assumption:** the limit of 4,096 B leaves room above the trial's 2,307 B for the parts it left out.
- **Assumption:** the generated file and the runtime come from one version of the package. After an upgrade the author generates again, and `--check` says when.
- **Assumption:** a server that serves another major contract is refused, by the generator and by the client.
- **Assumption:** the counts for the server of ours are those of its main branch on 2026-12-23. Its calls were counted by name, so calls through a renamed function are missing.
- **Assumption:** its real catalog generates as the reference tool's did. It was not run, as it needs that server's build; the first step of the work runs it.

## Out of scope

- Clients in other languages. They read the same OpenAPI document.
- Error codes in the OpenAPI document. That is a revision of ATIP-0052 with its own brief, after which the generator could read one document.
- A client for the CLI or the MCP binding.
- Following a step of `meta.next` or `error.hint` through the client.
- Retrying, caching, reconnecting a stream, and hooks for a UI library.
- Checking the data against its schema.
- A ready-made Effect module, until a second caller on Effect asks for one.

Approved: journey 2026-12-22T20:22:39Z (approval) — "clean plan review: round 1 approve, no open blocker (review 01MAFNSGC28FHAHWPGR2K19PZZ)" (delegated to orchestrator secretariat under policy sha256:f5e41e597a82a6805ebf44bc6f1bc90128f81a11771fc8bc2cd6567b86443263 after review 01MAFNSGC28FHAHWPGR2K19PZZ) (code tree 92ff4e9dcd7a59a8bee35beb929b641b7a67476d) (brief sha256:6df671dfea6e07f4af228b8aecdabd8071531254f918655c2973c7391ab6442c)
