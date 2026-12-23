# D69. A TypeScript client is one generated file, made from what the server serves

Date: 2026-12-23 · Version: 2.0 (draft) · Where: `packages/atip/src/client/`, `packages/atip/src/generate/`; answers
issue #195

What it settles:

- `atip-client generate` writes one TypeScript file over a small shared runtime, `@monotide/atip/client`. The types are
  not inferred from the declared operations: `defineTool` does not keep them, and a server in Rust or in another
  repository has none to give.
- The input is `openapi.json` and the operation document of each operation, both as the server serves them. The OpenAPI
  document alone names no error code. Adding the codes to it would change what every server serves
  ([D54](D54-one-declaration-three-surfaces.md), ATIP-0052), so the generator reads the operation documents too.
- A failure is returned, never thrown, and typed by the codes of the operation. `onFailure` sees each failed answer once,
  because no compiler finds a caller who ignores the answer.
- The client imports neither `effect` nor `zod`. A caller on Effect wraps the call; the package README has the wrapper.
- `generate --check` compares the committed file with the server, so a client that is out of date fails CI.

Set aside:

- **A runtime copied into each app.** A fix would reach an app only when it generates again.
- **Checking the data against its schema.** It would put a schema library into the bundle of each app.
  [D71](D71-client-decoding.md) replaces this line: an app may ask for the check.
- **Error codes in the OpenAPI document.** That is a revision of ATIP-0052 of its own. After it, the generator could read
  one document.

No specification changes, and neither does the Rust crate or the checker.
