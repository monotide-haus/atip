---
touches: []
waive:
  - rule: prose.code-citation
    section: outcome
    reason: "The import path is the promise a caller relies on."
  - rule: prose.code-citation
    section: flow
    reason: "The function name is what a caller writes."
  - rule: prose.code-citation
    section: detail
    reason: "Option names, codes and types are what a caller writes; the request asks for the files of each unit."
  - rule: prose.code-citation
    section: acceptance
    reason: "Error codes, option names and import paths are what the checks observe."
  - rule: prose.length
    section: detail
    reason: "The request asks for three shapes compared with costs, prior art, the typing of unknown kinds, and units with files."
  - rule: prose.length
    section: acceptance
    reason: "Each requirement has a passing and a failing case."
  - rule: prose.length
    section: brief
    reason: "The excess is the tables of Step detail and Acceptance."
---

# The generated TypeScript client checks every answer against generated Effect schemas

Source: spec/ATIP-0005-caller-tolerance.md#1-unknown-members-and-values, spec/ATIP-0052-http-openapi.md#1-derived-openapi-321-document-get-basesurfaceopenapijson-table-t11, spec/ATIP-0045-streams.md#1-stream-items, spec/ATIP-0022-catalog.md#5-operation, spec/ATIP-0020-argument-domains.md#2-keywords; decisions/D69-typescript-client.md, decisions/D51-schema-libraries.md, decisions/D68-schemas-from-declarations.md; the change `typescript-client`.

## Intent

`atip-client generate` writes types only. The client checks the envelope of an answer, not its data. An answer of another shape passes as the declared type and fails later, in a screen, with neither the operation nor the member named. An app on Effect has to decode every answer, and today it writes each schema by hand.

D69 set checking aside because it would put a schema library into the bundle of each app. A check that an app chooses puts it only where it is asked for.

## Desired outcome

==**An app passes one generated value to the client, and every answer it gets has the declared shape or is a failure that names the operation and the member.**==

- The value is one switch for all operations. There is none for a single operation.
- What a newer server adds passes and is kept: an object member, an enum value, a union kind.
- Request arguments stay as closed as today.
- `@monotide/atip/client` imports neither `effect` nor `zod`.

## User flow

==**An author generates two files, turns checking on where the client is made, and learns of a wrong answer at the call.**==

- **F1:** An author runs the generator and asks for decoders → gets the client and a file of decoders → CI compares both with the server.
- **F2:** An app passes the decoders to `createClient` → calls any operation → its answer is checked.
- **F3:** A server adds a member, an enum value or a union kind → the app calls it → gets the answer with the addition in it.
- **F4:** A server drops a required member or changes a type → the app calls it → gets a failure that names the operation and the member.
- **F5:** An app reads a stream → each event and the end are checked → a wrong one ends the stream with that failure.
- **F6:** An app author switches over the kind of a union → the compiler asks for the kind the client does not know → the author handles it.
- **F7:** The app runs on a phone → loads the decoders once → calls without building them again.

## Step detail

### F1 The shape, the command and the work

==**A second generated file of Effect schemas, which the client takes as an option.**==

| Shape | The app ships | Unknown members and values | Cost |
|---|---|---|---|
| (a) a second generated file of Effect schemas, passed to the client | Effect Schema and one schema for each declared type | enums are printed as strings; Effect's decoder drops undeclared members, so the client takes only its verdict | a second printer, tied to Effect 4; a decoded copy of each answer is built and thrown away; an app without Effect pays for the library; no zod decoders |
| (b) a validator without dependencies, generated from the same JSON Schema | a small checker and one description for each declared type | the checker states the rules itself, with no copy | the package writes and keeps a JSON Schema validator of its own, where D51 leaves validation to zod and Effect Schema; smallest bundle, fits every app |
| (c) a function of the runtime given the operation id and the raw data | what the app writes | the app decides | each app writes and keeps a decoder for each operation; a new operation passes unchecked unless the app notices; smallest change here |

**Recommended: (a).** The app that asks is on Effect and already ships the library, and the check is Effect's own, so the package carries no validator. The client receives (a) as a function of the shape of (c). It takes the operation id, the part (data or event) and the value, and answers the mismatch or nothing. The core therefore knows no library.

**Prior art**

| Project | Unknown enum value | Unknown union member | Tree shaking | Where the decoder is called |
|---|---|---|---|---|
| openapi-typescript with openapi-fetch | not checked: types only | not checked | types are erased; one small runtime | nowhere |
| Hey API with a validator | refused by default; open by replacing the enum resolver | not covered by the pages read | functions shake; the class form does not | in each SDK function, on each response |
| orval with runtime validation | refused: `zod.enum` | refused where it prints `zod.discriminatedUnion` | one function for each operation | in each request function, after parsing |
| `@effect/openapi-generator` 4.2.1 | refused: a union of literals | refused: an exclusive union of the known arms | one client object holds every operation | in the status handler of each operation |
| Speakeasy TypeScript | kept, typed `Unrecognized<string>` | replaced by an arm `UNKNOWN` that holds the payload | not compared | in the SDK, on each response |

Taken: checking that the app chooses (orval, Hey API) and an arm for the unknown kind (Speakeasy). Left: closed enums and unions, and rewriting the value.

Source: https://openapi-ts.dev/openapi-fetch/, https://heyapi.dev/docs/openapi/typescript/plugins/sdk, https://heyapi.dev/docs/openapi/typescript/plugins/concepts/resolvers, https://github.com/orval-labs/orval (packages/zod, packages/fetch), `@effect/openapi-generator` 4.2.1 `src/internal/httpClient.ts`, effect 4.2.1 `fromJsonSchemaDocument.ts`, https://www.speakeasy.com/blog/open-unions-typescript-type-theory

**The command** is `atip-client generate <source> --out <client> --decoders <file>`; `@monotide/atip/generate` gains `decoderSource(catalog)`.

- The file imports `effect` and types of the client, and exports one value, `decode`.
- The same catalog gives the same bytes.
- `--check` compares both files and names the operations that differ.
- A schema that cannot be printed as a decoder is refused with `CATALOG_INVALID` and the operation's name. Nothing is left unchecked in silence.

**The decision.** `decisions/D71-client-decoding.md` replaces the line of D69 that set checking aside. It settles that an app may pass generated decoders, that the core imports no schema library, and that an unknown kind has a type. The decision index lists it.

**The release** is `@monotide/atip` 0.15.0. No specification changes, and neither does the Rust crate or the checker.

| Unit | Does | Files, under `packages/atip/` unless rooted | After |
|---|---|---|---|
| U1 Runtime | the `decode` option, `malformed`, checked streams, the types `Decode` and `Unlisted` | `src/client/index.ts`; `test/client/decode.test.ts` (new), `test/client/cases.ts`, `test/client/without-globals.ts`, `test/client/size.test.ts` | |
| U2 Generator | the selector rule, the decoder printer, the new arm, `decoderSource` | `src/generate/decoders.ts` (new), `src/generate/index.ts`, `src/generate/print.ts`; `test/generate/decoders.test.ts` (new), `test/generate/types.test.ts`, `test/generate/source.test.ts`, `test/generate/support.ts` | the types of U1 |
| U3 Command | `--decoders`, and `--check` of both files | `src/generate/cli.ts`; `test/generate/cli.test.ts` | U2 |
| U4 Release | the record, the docs, the version, the export list | at the root: `decisions/D71-client-decoding.md`, `decisions/decisions.json`, `decisions/decisions.gen.md`, `approaches/typescript.md`, `CHANGELOG.md`; in the package: `README.md`, `package.json`, `test/export-surface.json` | U1 to U3 |

U2 first prints decoders for the catalog of the app that asks. A shape that cannot be printed changes this brief before more is built.

### F2 One switch

`createClient({ baseUrl, decode })`. Without `decode` nothing is checked and no schema reaches the bundle. With it, every operation is checked:

| Part of an answer | Checked |
|---|---|
| `data` of a success | yes |
| `data` of each stream event, and of a successful end | yes |
| `meta.contract` and the envelope | as today |
| `error` and `data` of a failure | no |
| the arguments of the request | no: the types hold them and the server enforces them |

An operation that the decoders do not know answers `malformed`, so a file older than the client is seen. Input types do not change: an unknown argument, enum value or union kind still fails the type check.

### F3 What passes

Only a missing required member or a value of another JSON type fails.

| The answer holds | Verdict |
|---|---|
| an object member the schema does not declare | passes, kept |
| a value outside an `enum` or a `const`, of the right type | passes, kept |
| a union member whose selector names no arm | passes, kept, when it is an object with a string selector |
| a known kind without a required member of its arm | fails |
| no required member; a value of another type, such as `null` where none is allowed or a fraction for an integer | fails |
| a string that breaks `pattern` or `format`, a value out of its bounds | passes: not a type |

- **The caller gets the parsed answer itself,** never what the decoder returns. Effect Schema drops undeclared members by default, and its option for them can otherwise only fail.
- **The selector** is found by the generator's own rule, in `anyOf` as in `oneOf`, whether or not the document marks the union. zod and Effect publish their unions as `anyOf`, which ATIP-0052 1.1 item 5 does not mark. The OpenAPI document does not change.
- **The rule:** the selector is a member that every arm declares as a string `const` or `enum`. Each arm is an object, no string is in two arms, and at most one arm does not require it. A `null` arm is set aside. Of several such members, the one that sorts first counts. In the schemas the selector alone keeps its known values.
- **A union without a selector** passes when one arm passes. Arms may overlap, since enum values are not asked for.
- **An object schema without members** still refuses a value that is no object.
- **An integer** is a number without a fraction, of any size.
- **A schema that refers to itself** is printed through `suspend`.
- **`allOf`:** a branch that only constrains, by `pattern`, `format` or a bound, is dropped, as the typed profile of ATIP-0052 1.1 item 5 drops it. A branch that describes a shape is refused as unprintable.

### F4 The failure

`{ ok: false, error: { code: "malformed", operation, member, message, refused: false, retryable }, meta }`

- `member` is a JSON Pointer into the envelope, such as `/data/items/3/title`. It names the first mismatch.
- In a union with a selector it names the member inside the arm the selector names.
- In a union without one it names the member inside the arm when exactly one arm has the value's JSON type, as for a nullable object. Otherwise it names the union.
- `message` says what type was expected and what was found. It never holds the value, which may be a secret.
- `refused` is `false`: the server answered success and may have changed something. `retryable` is `true` only where a repeat is safe.
- `onFailure` hears it once. A `decode` that throws is `malformed` too; no call rejects.

The code is new in the client's error type, so a caller whose `switch` covers every code adds one case.

### F5 Streams

An event is checked before it is yielded. At the first that fails, the client cancels the request and yields no more, and `end()` answers `malformed`. The `data` of a successful end is checked the same way. An item of an unknown type is left out, as today.

### F6 The type of an unknown kind

In answer types, a union selected by a member gets one more arm: that member alone, typed `Unlisted`.

- `Unlisted` is exported by `@monotide/atip/client`: a string literal type of its own that equals none of the known values, so both `switch` and `===` narrow.
- The known arms narrow as today. The `default` of a `switch` holds the new arm, so an exhaustiveness check does not compile until the caller handles it.
- The arm is there with and without `decode`, since such a value arrives either way. It replaces the choice of the change `typescript-client` to type the union without the document's `Unknown` arm.
- Input types print the closed union. A named type that both an input and an answer use keeps its name for the answer. Where the two differ, the input is a closed `<Name>Input`.
- Enums stay typed closed, as ATIP-0052 1.1 has them. An unknown value reaches the caller as it is.

Cost: a caller that assigns such a union to a closed type of its own no longer compiles until it handles the arm. A member common to all known arms is read only after narrowing to them. The literal is not a value a server sends: a `Record` keyed by the kind asks for its key, and types the lookup of a new kind as present.

### F7 Phone engines

- Each schema and its decoder is a constant of the module, made when it loads. The generated file has no schema constructor call inside a function body; a `suspend` thunk only returns a constant.
- Effect 4 interprets a schema unless its compiler is installed. The file installs none, so no code is built at run time, which some engines forbid.
- The schemas of all operations are in the bundle: one value holds them, and nothing is shaken out.
- The package's tests record the gzipped size of the reference tool's decoders beyond Effect. The app measures decoding time and bundle size on its devices later.

## Acceptance

==**Each requirement has a passing and a failing case, run by the package's tests against the reference tool and written catalogs.**==

| Flow | Passes | Failure case |
|---|---|---|
| F1 | the client and decoders of the reference tool pass the type check, as do those of a schema that refers to itself; a string with two patterns under `allOf` prints; a saved catalog and the running server give the same bytes | a schema that cannot be printed, such as one with an `allOf` branch that describes a shape, exits 2 with `CATALOG_INVALID`, names the operation and writes no file; a changed output schema makes `--check` exit 1 and names it |
| F2, one switch | with `decode`, a wrong answer of each operation is `malformed`; every success answer of the reference tool and of `examples/http` passes | an object of decoders for single operations as `decode` fails the type check; an operation the decoders do not know answers `malformed` |
| F2, core | a client made without `decode` bundles no `effect` and no schema and stays under 4,096 B gzipped | an import of `effect` or `zod` by `@monotide/atip/client` fails the test |
| F2, requests | the input types are those of today | an unknown argument, enum value or union kind in an input fails the type check |
| F3 | an extra member at every depth, an unknown enum value, an integer past 2^53 and an unknown union kind reach the caller deep-equal to what was sent; the kind also from an `anyOf` union that the document does not mark | a known kind without a required member is `malformed`, in `anyOf` as in `oneOf`, and passes neither as an unknown kind nor as another arm; so is a string where an object is declared, with members or without |
| F4 | the failure holds the operation and the pointer of the member, also inside a nullable object and inside the arm a selector names, and reaches `onFailure` once | a secret string in a member of the wrong type appears in no field of the failure; a `decode` that throws answers a failure and rejects nothing |
| F5 | good events and a good end pass | a wrong third event: two are yielded, the request is cancelled and `end()` names the member; wrong end data makes `end()` `malformed` |
| F6 | a `switch` or `===` on the kind of a `oneOf` or `anyOf` union narrows each known arm to its members | an exhaustiveness check that leaves out the new arm fails the type check; an input union has no such arm, also where an answer uses the same named type |
| F7 | the cases of F2 to F5 pass without `URL`, `TextDecoder` and the other globals the client does without, and with `eval` and `Function` disabled | a schema constructor inside a function body of the generated file, a `suspend` thunk that does more than return a constant, or code built at run time fails the test |

## Questions and assumptions

No question needs an answer before the work starts.

- **Assumption:** "every answer" means its data, its events and its end. To check `meta` too, the contract's schemas would join the file.
- **Assumption:** enums stay closed in the types. To force a caller to handle an unknown value too, answer types would widen every enum, and each place that assigns one to a closed type would stop compiling.
- **Assumption:** one mismatch is reported, the first.
- **Assumption:** the cost of a decoded copy is accepted until it is measured. If decoding is too slow on a device, Effect's ahead-of-time compiler is the next thing to try, with a brief of its own.
- **Assumption:** TypeScript narrows the known arms beside `Unlisted` as F6 declares it. The type test of F6 proves it; if it does not, this brief changes.
- **Assumption:** the catalog of the app that asks can be printed, and Effect Schema runs on its engine. Neither was run.

## Out of scope

- Decoders in zod, and a checker without a library.
- A switch for a single operation.
- Checking request arguments, `meta` or a failed answer.
- A ready-made Effect client or layer: the README's wrapper carries `malformed` into the error channel.
- Measuring time and size on a device.

Approved: journey 2026-12-23T11:27:47Z (approval) — "clean plan review: round 3 approve, no open blocker (review 01MAH9Y3CTNB9SP0035FGGRXTG)" (delegated to orchestrator secretariat under policy sha256:f5e41e597a82a6805ebf44bc6f1bc90128f81a11771fc8bc2cd6567b86443263 after review 01MAH9Y3CTNB9SP0035FGGRXTG) (code tree ae67c0e0f1651f83736843c66ddaad7159ebca6f) (brief sha256:e5871944acfa810154c4d1a29216c4882b0bb02db51d74df4a0a0a921d1d8a05)
