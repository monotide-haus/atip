# D74. What a host and the package give each other is an Effect

Date: 2026-12-28 · Version: 2.1 (open) · Where: `packages/atip/src/`; TypeScript package only

Handlers were Effects, and everything around them was a promise or a plain function: `authorize`, `authenticate`, the
stores, `call.emit`, and the handlers of the three bindings. Each promise cut the request in two. A hook could not see the
service, the span or the caller of its request, so a host on Effect carried them around the package in
`AsyncLocalStorage` and ran a new program inside each hook. A caller that left stopped nothing.

What it settles:

- **Every hook and every store method answers an Effect that may need services `R`.** The types join them into the
  `R` of the tool and of its handlers, so a service that nobody provides does not compile.
- **A request is one Effect, and the host runs it.** The host provides services around it, one value per request if it
  likes. `toWebHandler` is the one function that makes a promise of a handler, for a host without a runtime.
- **The handler takes and answers the web's `Request` and `Response`.** Effect's `HttpServerRequest` converts to one and its
  `HttpServerResponse` is made from the other, while a handler over Effect's own types would make a worker, a test and
  `Bun.serve` build an Effect server to call it.
- **An expected failure is typed, and a defect stays a defect.** `authorize` and `authenticate` fail with a
  `ToolFailure`. A store that is down fails with a `StoreFailure`. What the caller is told of each does not change.
- **A caller that leaves interrupts what can stop without loss.** A write or a `commit` that was entered runs to its end
  and finishes its key: stopped midway, it would leave work that nobody can account for.

Set aside:

- **Taking both shapes, or an adapter for promises.** `Effect.promise` and `Effect.tryPromise` are that adapter.
- **A layer given to `defineTool`.** It is built once, so it cannot hold what belongs to one request.
- **The request as an argument of every store method.** Each interface would name what one host needs.
- **Interrupting a write.** Its key would be unknown after every lost connection. A handler that must end sooner bounds
  itself with `Effect.timeout`.

What a tool serves does not change, and neither do the specifications, the Rust crate and the checker.
