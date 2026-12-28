# D73. A wait that runs out is answered `503`

Date: 2026-12-28 · Version: 2.1 (open) · Where: `ATIP-0014` 3, `ATIP-0051` 1.2, `ATIP-0052` 1.1; the TypeScript package, the
crate and the checker

A `TIMEOUT` failure was answered `504 Gateway Timeout`. A gateway or CDN in front of a server can replace the body of a
`504` with a page of its own, as Cloudflare documents for a `502` or `504` of an origin, and a deployed tool's callers
then read neither the code, `retryable` nor `meta.next`. RFC 9110 15.6.5 also gives `504` to a gateway that waited on
another server.

What it settles:

- **A tool that declares `2.1` answers `TIMEOUT` with `503`,** with `Retry-After` when `error.retryAfter` is present. A
  `503` passes a gateway with its body, and says what is meant: not now, repeat later.
- **A tool that registers a `TIMEOUT` code declares `2.1`.** The package and the crate declare it from the error registry,
  with no option.
- **A tool that declares `2.0` keeps `504`.** A caller and the checker read a `2.0` tool as before. `ATIP-0004` 2.1
  calls a changed status mapping a major change; this one binds only tools that declare `2.1`.
- **In the derived OpenAPI document** the wait is listed under `503`, whose description holds both texts where the
  operation can also be `UNAVAILABLE`.

Set aside:

- **`408`.** Some clients send a request again by themselves after it.
- **`500`.** It says the tool failed, and that repeating is not expected to help.
- **An option to keep `504`.** Two answers for one failure, and a tool behind a gateway would have to find out which it
  needs.
