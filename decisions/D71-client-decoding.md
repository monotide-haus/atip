# D71. An app may have every answer of the generated client checked

Date: 2026-12-23 · Version: 2.0 · Where: `packages/atip/src/client/`, `packages/atip/src/generate/`; replaces one line of
[D69](D69-typescript-client.md)

D69 set aside checking the data against its schema, because that would put a schema library into the bundle of each app.
Unchecked, an answer of another shape passes as the declared type and fails later, with neither the operation nor the
member named. A check that an app chooses puts the library only where it is asked for.

What it settles:

- **An app may pass generated decoders.** `atip-client generate --decoders <file>` writes Effect schemas beside the
  client, and `createClient({ baseUrl, decode })` takes them. It is one switch for all operations. An operation the
  decoders do not know is a failure, so a file older than the client is seen.
- **The client imports no schema library.** `decode` is a function of the operation id, the part and the value, which
  answers the first mismatch or nothing. The caller gets the answer as it was parsed, never what a decoder built.
- **Only a missing required member or a value of another JSON type fails.** What a newer server adds passes and is kept:
  an object member, an enum value, a union kind. A broken `pattern`, `format` or bound is not another type.
- **The failure is `malformed`,** with the operation, a JSON Pointer to the member and the types expected and found, and
  never a value. `refused` is `false`, since the server answered success and may have changed something.
- **An unknown kind has a type.** In answer types, a union selected by a member has one more arm: that member alone, typed
  `Unlisted`, with and without decoders. `Unlisted` is the literal type of a string enum, so `switch` and `===` still
  narrow the known arms. A member that all known arms have can be read only after the kind is narrowed, since nothing
  promises it on an unknown kind. A `Record` keyed by the member asks for a key of `Unlisted` too, and a caller keys it
  by the known values.
- **The selector is found by the generator's own rule, in `anyOf` as in `oneOf`.** zod and Effect publish their unions as
  `anyOf`, which ATIP-0052 does not mark. It is a member that every arm declares as a string `const` or `enum`. Each arm
  is an object, no string is in two arms, and at most one arm does not require the member. A `null` arm is set aside. Of
  several such members, the one that sorts first counts.

Set aside:

- **A validator of the package's own, without dependencies.** The package would write and keep a JSON Schema validator,
  where [D51](D51-schema-libraries.md) leaves validation to zod and Effect Schema.
- **A function that each app writes for each operation.** A new operation would pass unchecked until the app noticed.
- **A branded string for `Unlisted`.** It compares with every literal, so only a `switch` would narrow beside it.
- **Open enums in the types.** Each place that assigns one to a closed type would stop compiling.

No specification changes, and neither does the Rust crate or the checker.
