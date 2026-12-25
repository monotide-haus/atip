---
id: ATIP-0037
title: HTTP request
status: candidate
requirement: mandatory
binds: [tool, caller]
wire: atip/2
depends: [ATIP-0015@2.2, ATIP-0021@1.2, ATIP-0024@2.1, ATIP-0029@1.1]
conformance: spec/coverage.json
implemented-in: [packages/atip, crates/atip]
x-level: L1
revisions:
  - {rev: "1.0", date: "2026-12-03", class: major, author: atip-COL, reviewer: Spec2Review, summary: "first numbered draft: how an operation becomes an HTTP request: method and path, where each argument travels, how a caller renders a step, and what a URL never carries, moved from the HTTP binding and the core without a change of rule"}
  - {rev: "2.0", date: "2026-12-03", class: major, author: atip-COL, reviewer: Spec2Review, decision: decisions/D64-id-admits-colon-and-at.md, summary: "an `id` and a `parent` travel in a path segment unencoded and match `^[A-Za-z0-9._~:@-]+$`; a client renders `:` and `@` of a segment as they are"}
  - {rev: "3.0", date: "2026-12-05", class: major, author: atip-COL, reviewer: Spec2Review, decision: decisions/D63-level-is-per-sentence.md, summary: "the rule that a secret never travels in a URL or an `Idempotency-Key` header, and is never an item `id`, a `parent` id, a `cursor` or a `planDigest`, is stated at L0"}
  - {rev: "4.0", date: "2026-12-05", class: major, author: atip-COL, reviewer: Pr86Review, summary: "every `401 Unauthorized` (`AUTHENTICATION_REQUIRED`, any reason) is exempt from `Accept-Query`, no longer only the reason `MISSING`: ATIP-0038 1 answers a `401` at step 1 before the route resolves, and the methods of a route would leak its shape"}
  - {rev: "4.1", date: "2026-12-23", class: minor, author: atip-COL, reviewer: CloseReview, status: candidate, summary: "candidate: every MUST names its check in `spec/coverage.json`, or the reason why no program can judge it"}
  - {rev: "4.2", date: "2026-12-25", class: minor, author: atip-COL, reviewer: ReplayTextReview, summary: "4 step 5: a step of a `delete` with an argument that a `DELETE` request cannot carry does not render"}
---

# ATIP-0037: HTTP request

This specification defines, in the `atip/2` contract, the HTTP request of an operation: its method and path, where each argument travels, how a caller renders a step into a request, and what a URL never carries.

The key words MUST, MUST NOT, REQUIRED, SHOULD, SHOULD NOT, RECOMMENDED, MAY and OPTIONAL are to be read as in BCP 14 (RFC 2119, RFC 8174) when, and only when, they appear in all capitals.

## 1. Surface prefix, routes and path resolution (Table T1)

1.1. **`{base}` and `{surface}`.** `{base}` is the optional deployment URL prefix under which the tool is mounted
(such as `""` at `https://api.example.com` or `"/acme"` at `https://api.example.com/acme`). `{surface}` is the tool's
surface version segment declared in `tree.surface` (`"v1"`, ATIP-0022 3.1), which is always the first segment
under `{base}` (`{base}/v1/...`). The protocol contract version (`atip/2`, `2.0`) travels in `meta.contract` and
`meta.contractVersion` inside the envelope and MUST NOT appear as a URL segment.

1.2. **Route folding from the operation declaration.** Every operation's HTTP path and method follow mechanically from
its `{collection}.{verb}` name, its `effect`, its `on` scope (`"collection"` or `"item"`), and its collection's
`parent` and `singleton` properties (ATIP-0018 1.2); nothing is chosen per route:

| Operation declaration | HTTP method(s) | Route under `{base}` |
|---|---|---|
| `c.list` | `GET`, `HEAD`, `QUERY` | `/{surface}/c` |
| `c.get` (non-singleton) | `GET`, `HEAD`, `QUERY` (when `c` has `include` or other body arguments) | `/{surface}/c/{id}` |
| `c.create` | `POST` | `/{surface}/c` |
| `c.update` (non-singleton) | `PATCH` | `/{surface}/c/{id}` |
| `c.delete` | `DELETE` | `/{surface}/c/{id}` |
| Action `c.verb`, `on: "collection"`, `effect: "read"` | `GET`, `HEAD`, `QUERY` | `/{surface}/c/{verb}` |
| Action `c.verb`, `on: "collection"`, `effect: "write"` or `"destructive"` | `POST` | `/{surface}/c/{verb}` |
| Action `c.verb`, `on: "item"`, `effect: "read"` | `GET`, `HEAD`, `QUERY` | `/{surface}/c/{id}/{verb}` |
| Action `c.verb`, `on: "item"`, `effect: "write"` or `"destructive"` | `POST` | `/{surface}/c/{id}/{verb}` |
| Singleton `s.get` | `GET`, `HEAD`, `QUERY` | `/{surface}/s` |
| Singleton `s.update` | `PATCH` | `/{surface}/s` |
| Singleton action `s.verb` (`on: "collection"`) | `GET`/`HEAD`/`QUERY` (`read`) or `POST` (`write`/`destructive`) | `/{surface}/s/{verb}` |
| Root operation `verb` (`schema`, `lint`, `build`) | `GET`/`HEAD`/`QUERY` (`read`) or `POST` (`write`/`destructive`) | `/{surface}/{verb}` |
| Any operation on a collection `c` with `parent: "p"` | Same method as above | `/{surface}/p/{parent}/c...` (e.g. `GET /{surface}/plans/{parent}/plan-items/{id}`) |

`skills.list` and `skills.get` fold like any operation.

1.3. **Path resolution and collision rules.** The server resolves the path its HTTP stack delivers, and
percent-decodes each segment once. A path with dot-segments (`.`, `..`, or their percent-encoded forms) is equivalent to
the path RFC 3986 §5.2.4 reduces it to, and many stacks deliver only the reduced path (the Fetch `Request` of Bun,
Deno and Workers does); the server then answers the reduced path. The server applies no reduction of its own: a `.` or
`..` segment that does reach it in the position of an `id` or `parent` is that value, and is refused under
ATIP-0018 1.4. What keeps a dot-segment from selecting another resource is the caller's side of that rule: a
tool issues no such `id`, and a client refuses to render one into a path (section 4). The server then matches
the segments from left to right against the HTTP catalog using the collision rules R1–R5 of ATIP-0018 1.3:

- After `/{surface}`, a segment matches either a root operation `verb` or a `collection` (disjoint by R1).
- After `/{surface}/{collection}`, a segment that equals the `verb` of an action with `on: "collection"` on that
  collection resolves to that action (R2: the action verb wins over an item `id`); otherwise, if the collection is not a
  singleton, the segment is taken as the item's `id`.
- After `/{surface}/{collection}/{id}`, a segment matches either the `verb` of an action with `on: "item"` on that
  collection or a child collection whose `parent` is `{collection}` (disjoint by R3).
- A request to bare `{base}` or `{base}/{surface}` (or `{base}/{surface}/`) names no operation and is refused with HTTP
  `400 Bad Request` and `OPERATION_REQUIRED`, `expected` listing the root operations and collections (ATIP-0018 1.2). Because on HTTP the method is the verb, no other path returns `OPERATION_REQUIRED`.
- Any other path that matches no operation route in the HTTP catalog is a missing resource (RFC 9110) and is refused
  with HTTP `404 Not Found` and `OPERATION_NOT_FOUND`. That includes a path that names a known collection which has no
  collection-scoped route (such as `/{surface}/c` when `c` offers only item-scoped operations), a path with an empty
  segment (`/{surface}/members/`, `/{surface}/pages//comments`, or a trailing slash on an operation route), and a path
  with a segment whose percent-decoded bytes are not UTF-8 (`/{surface}/members/%FF`): an empty or undecodable segment
  matches nothing, an item `id` or `parent` included. This rule covers requests that reach the tool's router. A request
  target that is not valid URI syntax (`%ZZ`) may be refused earlier by the HTTP server with `400 Bad Request` (RFC
  9112 §3.2), in a response the HTTP binding does not define; one that does reach the router matches nothing likewise. The
  `expected` of the `404` lists the operation ids of
  the deepest collection the path resolved before the segment that matched nothing (`/{surface}/members/7/nope` lists
  the `members.*` operation ids; `/{surface}/pages/3/comments/9/nope` lists `comments.*`), or the root list of
  ATIP-0018 1.2 when no collection resolved (`/{surface}/nope`) (subject to the authentication ordering of ATIP-0038 1 (Table T10), so unauthenticated requests to a closed deployment receive `401` instead).

## 2. `GET` or `QUERY` for `read` operations

2.1. **Selection per request.** A `read` operation (`list`, `get`, a `read` action, or a `read` root operation such as
`schema`) is invoked with `GET` (or `HEAD`) when, after the path segments (`id`, `parent`) and the URL query parameters
(the control arguments of section 3) are extracted, no argument remains for the request body. It is invoked with `QUERY` (RFC
10008) and a JSON object body (`Content-Type: application/json`) when one or more non-control arguments (`where`, `sort`,
`include`, or the operation's own arguments) are passed. A `QUERY` request whose JSON body is `{}` (or zero bytes with
`Content-Type: application/json`) is also accepted and answered identically to the `GET`.

2.2. **Allowed methods on a `read` route.** A `read` route accepts `GET` and `HEAD` unless the operation has a
`required: true` body argument, and accepts `QUERY` unless the operation declares no body arguments at all (an operation
that takes only `id`, `parent` and control arguments, such as a `get` on a collection without `query.relations`, takes
only `GET`, `HEAD` and `OPTIONS`). Every response (2xx, 304, 4xx or 5xx, `OPTIONS` included) from a route that accepts
`QUERY` (except a `401 Unauthorized` response, that is, `AUTHENTICATION_REQUIRED` with any reason, ATIP-0038 1 steps 1, 3 and 5) MUST
carry the header
`Accept-Query: application/json` (an RFC 9651 Structured Field List, RFC 10008 §3). A `401` carries none, whatever its
reason: the credential is judged at step 1 of ATIP-0038 1 before the route is resolved, so advertising the methods of a
route would leak its shape to a request that is not allowed to know it.

2.3. **`OPTIONS`.** Every route that serves one or more operations (and every discovery route of ATIP-0052 1) accepts
`OPTIONS` in the order of ATIP-0038 1 (Table T10) and responds with HTTP `204 No Content`, `Allow` listing every method that
route accepts (`GET, HEAD, QUERY, POST, OPTIONS`), `Accept-Query: application/json` when `QUERY` is among them, and
`Link: <{base}/{surface}/openapi.json>; rel="service-desc"`.

## 3. Where each argument travels (Table T2)

The HTTP binding extracts the operation's input document from four places and reassembles them into one JSON input
document before running `Input` validation (ATIP-0024 1.1 step 2). Each argument has exactly one carrier on HTTP:

| Argument | HTTP carrier | Reassembled key in input document | `error.field` on fault |
|---|---|---|---|
| `id` of an operation on an item (`get`, `update`, `delete`, `on: "item"`); `parent` | URL path segment, unencoded (`^[A-Za-z0-9._~:@-]+$`, neither `.` nor `..`, not a collection action verb by R2) | `"id"`, `"parent"` | `"/id"`, `"/parent"` |
| `id` of `create` or an `on: "collection"` action (where declared) | Member of the JSON request body | `"id"` | `"/id"` |
| The six control arguments: `limit`, `cursor`, `all`, `fields`, `commit`, `planDigest` | URL query parameters, at most one occurrence each, in the text form of 3.1 | `"limit"`, `"cursor"`, `"all"`, `"fields"`, `"commit"`, `"planDigest"` | `"/limit"`, `"/cursor"`, `"/all"`, `"/fields"`, `"/commit"`, `"/planDigest"` |
| `idempotencyKey` | Request header `Idempotency-Key` as an RFC 9651 Structured Field String (ATIP-0049 1), on `POST`, `PATCH` or `DELETE` | `"idempotencyKey"` | `"/idempotencyKey"` |
| Credentials | `Authorization` header (never in the input document) | — | — |
| All other arguments (`where`, `sort`, `include`, `dryRun`, `wait`, `timeout`, and operation arguments) | Members of the UTF-8 JSON object request body (`Content-Type: application/json`) on `QUERY`, `POST`, `PATCH` | Their camelCase argument names | `"/<name>"` (`"/where"`, `"/tag"`, etc.) |

3.1. **Text form of control arguments in the URL query string.** Only the six control arguments (and only those
accepted by the operation) may appear in the URL query string on an operation route. Each parameter value is
percent-decoded once by RFC 3986 (a raw `+` is U+002B PLUS SIGN, never a space) and parsed according to this table:

| Control argument | Valid URL text form | Malformed syntax (`400`, `SYNTAX`) | Invalid domain value (`422`, `INVALID_VALUE`) |
|---|---|---|---|
| `limit` | Base-10 digits `^(0\|[1-9][0-9]*)$` within ±(2^53−1) (e.g. `limit=50`) | Non-digits, sign, leading zero (`?limit=abc`, `?limit=05`, `?limit=`) | `limit=0`, or above `query.limits.maxLimit` |
| `all`, `commit` | Exact lowercase `"true"` or `"false"` (`commit=true`) | `"1"`, `"yes"`, `"TRUE"`, empty `?all=` or bare `?all` | — |
| `cursor`, `planDigest` | Percent-encoded string (`planDigest=sha256%3A9f2c...`) | Invalid percent-encoding (`%ZZ`) | Empty string (`?cursor=`), or rejected by `CURSOR_INVALID` / `PLAN_STALE` |
| `fields` | Comma-separated ATIP-0029 1 field paths, percent-encoded (`fields=name,profile.name`); commas inside bracketed keys `["..."]` do not split | Invalid percent-encoding | Empty piece (`?fields=a,,b` or `?fields=`), or path not in `outputs[].fields.paths` |

A query parameter that is not one of the six control arguments, a control argument not accepted by the operation, a
control argument given more than once (`?limit=10&limit=20`), or a control argument whose text fails the syntax column
above is a framing error: HTTP `400 Bad Request`, `INPUT_INVALID`, reason `SYNTAX`, with `error.field` set to the
control argument's pointer (`"/limit"`) when the parameter name is one of the six control arguments and `""` otherwise.

3.2. **One carrier per argument.** An argument that belongs to the URL path (`id` on an item operation, `parent`), the
URL query string (the six control arguments), or the `Idempotency-Key` header (`idempotencyKey`) MUST NOT appear inside
the JSON request body. If the JSON request body contains any of those keys, it is refused during `Input` validation as an
unknown body property with HTTP `422 Unprocessable Content`, `INPUT_INVALID`, reason `UNKNOWN_ARGUMENT`, `field`
`"/<key>"`.

3.3. **Request body rules by method.**

- A request **has a body** when it carries `Content-Length` above `0` or any `Transfer-Encoding` header (RFC 9112 §6.3).
- On `GET`, `HEAD`, `DELETE` and `OPTIONS`, the request MUST NOT have a body. A `GET`, `HEAD`, `DELETE` or `OPTIONS`
  request that has a body is refused with HTTP `400 Bad Request`, `INPUT_INVALID`, reason `SYNTAX`, `field` `""`.
- On `QUERY`, the request MUST carry `Content-Type: application/json` (parameters such as `charset=utf-8` allowed), even
  when the body is zero bytes (RFC 10008 §2). A `QUERY` without `Content-Type` is refused with `400 Bad Request`
  (`INPUT_INVALID`, reason `SYNTAX`); a `QUERY` with any other media type is refused with `415 Unsupported Media Type`
  and `Accept-Query: application/json`. A zero-byte body (or empty chunked body) with `Content-Type: application/json` is
  parsed as `{}`.
- On `POST` and `PATCH`, a request without a body (`Content-Length: 0` or no body headers) is accepted as `{}` with or
  without `Content-Type`. A `POST` or `PATCH` that has a body and lacks `Content-Type` is refused with `400 Bad Request`
  (`INPUT_INVALID`, reason `SYNTAX`); one whose `Content-Type` is not `application/json` is refused with `415
  Unsupported Media Type` and `Accept: application/json` (plus `Accept-Query: application/json` if the path also accepts
  `QUERY`).
- `Accept` request headers are not negotiated: the server always responds with `application/json` (on 2xx),
  `application/problem+json` (on 4xx/5xx), or `text/event-stream` (on a started stream).

## 4. Rendering a step `{operation, arguments}` to an HTTP request (Table T9)

A caller renders a core step `{operation, arguments}` into an HTTP request using the catalog's `tree` (`surface`,
`collections`, `operations`):

1. **Validate path arguments locally.** If `arguments` holds `parent`, or holds `id` for an operation on an item (`get`,
   `update`, `delete`, or an action with `on: "item"` on a non-singleton collection), verify that each value matches
   `^[A-Za-z0-9._~:@-]+$`, is neither `"."` nor `".."`, for `id` does not equal the verb of any `on: "collection"` action
   on that collection, and for `parent` does not equal the verb of any `on: "collection"` action on the parent
   collection (ATIP-0018 1.3 R2, 1.4). Refuse to render if any check fails.
2. **Build the URL path:**
   - For a root operation (`operation` has no `.`): `{base}/{surface}/{operation}`.
   - For a collection operation `c.verb`: start with `{base}/{surface}` (if `c` declares `parent: "p"`, append
     `/{p}/{arguments.parent}`), then append `/{c}`. If the operation is on an item (`get`, `update`, `delete`, or an
     action with `on: "item"`) and `c` is not `singleton: true`, append `/{arguments.id}`. If `verb` is not one of the
     five standard verbs (`list`, `get`, `create`, `update`, `delete`), append `/{verb}`.
3. **Extract URL query parameters:** For each of the six control arguments (`commit`, `planDigest`, `limit`, `cursor`,
   `all`, `fields`) present in `arguments`, format its value according to 3.1 (`fields` joined by `,`, each value
   percent-encoded by RFC 3986) and append it to the URL query string.
4. **Extract `Idempotency-Key`:** If `idempotencyKey` is present in `arguments`, set the request header
   `Idempotency-Key` to the RFC 9651 Structured Field String serialisation of `arguments.idempotencyKey` (enclosed in
   `"..."` with `\` and `"` escaped).
5. **Build the body and select the HTTP method:** Let `bodyArgs` be `arguments` with `parent`, the six control
   arguments, `idempotencyKey`, and (for an operation on an item) `id` removed:
   - If the operation's `effect` is `"read"`: if `bodyArgs` has no keys, the method is `GET` with no request body; if
     `bodyArgs` has at least one key, the method is `QUERY` with `Content-Type: application/json` and `bodyArgs`
     serialised as compact UTF-8 JSON.
   - If the verb is `create` (or any `write`/`destructive` action or root operation): the method is `POST`, with
     `Content-Type: application/json` and `bodyArgs` (`{}` when empty) as the JSON body.
   - If the verb is `update`: the method is `PATCH`, with `Content-Type: application/json` and `bodyArgs` (`{}` when
     empty) as the JSON body.
   - If the verb is `delete`: the method is `DELETE` with no request body. Refuse to render if `bodyArgs` has any key: no
     part of the request carries it, and a `delete` takes no such argument (ATIP-0018 1.5).

## 5. URLs and secrets

5.1. On HTTP (section 3), an item's `id`, its `parent` id, and the six
control arguments (`limit`, `cursor`, `all`, `fields`, `commit`, `planDigest`) travel in the URL path or query string and may appear in access logs. At L0, a secret MUST NOT be used as an item
`id`, a `parent` id, a `cursor` or a `planDigest`, and never travels in a URL or an `Idempotency-Key` header.
