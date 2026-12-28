# D72. An operation's code is given one object, by name

Date: 2026-12-28 · Version: 2.1 (open) · Where: `packages/atip/src/operation.ts`; TypeScript package only

A handler took the arguments and a context by position, and a destructive `commit` took the plan between them. Two values
by position can be swapped or misread, and one more value either goes last, wherever it belongs, or breaks every handler.

What it settles:

- **What the code of an operation is given is one object:** `{ call, input }`, and `{ call, input, plan }` for `commit`.
  `input` is what the input schema decoded; `call` is the call it answers. A handler names what it uses, in any order.
- **The rule is the same for every function of a declaration that is given more than one value:** the handler, `plan`,
  `commit`, `reconcile`, `context` and `resolve`. A later member breaks no handler that does not use it.
- **A function that is given one value takes that value:** `inspect`, `text`, a validator's `check`, `authorize`, and the
  hooks of the bindings.

Set aside:

- **Taking both shapes for a while.** A function does not say which one it was written for, and each reader of a
  declaration would have to know both.
- **The arguments and the call in one flat object.** An argument may be named `caller` or `request`.
- **Named objects for the stores.** `reserve(scope, fingerprint)` and `write(key, digest)` are interfaces that a store
  implements, not code of an operation, and they stay.

No specification changes, and neither does the Rust crate or the checker.
