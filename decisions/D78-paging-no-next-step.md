# D78. In 2.1, `meta.page.nextCursor` carries the next page alone

Date: 2027-01-01 · Version: 2.1 (open) · Where: `spec/ATIP-0028-paging.md`, `schema/envelope.schema.json`

Every paged answer in `2.0` carried the opaque continuation cursor twice: once in `meta.page.nextCursor`, and a second
time inside a `meta.next` step repeating the request's arguments with `"cursor": "<meta.page.nextCursor>"` and the fixed
reason `"the next page"`. That step added no information the caller did not already hold — the caller already knew the
operation id and the arguments it sent, and `meta.page.nextCursor` already carried the token — while doubling the
cursor's byte cost in every paged response an agent reads into its context window.

What it settles:

- **`meta.page.nextCursor` is the sole place a `2.1` tool sends the continuation cursor (ATIP-0028 1.1).** A tool that
  declares `2.1` SHOULD NOT repeat it as a next-page step in `meta.next`; `@monotide/atip` stops adding the automatic
  next-page step on `2.1`.
- **A `2.0` tool keeps its wire output byte for byte.** Because `2.0` is closed, a tool that declares `2.0` still
  carries the matching next-page step in `meta.next` and `atip check` keeps judging `page.next-cursor-without-step` for
  `2.0` answers.
- **If a `2.1` tool still includes a next-page step in `meta.next`, it stays truthful.** Its `cursor` and other
  arguments MUST still match `meta.page.nextCursor` and the request, and a step with `cursor` (other than a preview's
  commit step, ATIP-0041 1.5) when `nextCursor` is absent remains forbidden on every minor.
- **Callers and `atip check` page from `meta.page.nextCursor`.** A caller repeats its request arguments with
  `"cursor": "<meta.page.nextCursor>"` (or follows the next-page step in `meta.next` when present). `L1.paging` follows
  the next-page step when present and otherwise builds the second page request directly from the first request's
  arguments and `meta.page.nextCursor`.
- **Nothing else in paging changes.** `meta.page.returned`, `meta.page.total`, `meta.truncated`, cursor binding
  (ATIP-0028 1.2), HTTP `Link: rel="next"` (ATIP-0014 2), stream resume (ATIP-0045 1.4), and destructive preview commit
  steps (ATIP-0041 1.5) are unchanged.

Set aside:

- **Dropping `meta.page.nextCursor` and keeping only `meta.next`.** `meta.page.nextCursor` is the sole signal of more
  pages (ATIP-0028 1.1), drives HTTP `Link: rel="next"` (ATIP-0014 2) and stream resume (ATIP-0045 1.4), and is what
  clients read directly; removing it would break the envelope shape and require `atip/3`.
- **Cross-referencing `meta.page.nextCursor` from `meta.next`.** Every step in `meta.next` MUST validate against the
  operation's `Input` schema and execute without substitution (ATIP-0021 1.1); a placeholder or JSON pointer is not a
  valid opaque `cursor` string, and the surrounding `operation`, `arguments` and `reason` object would still duplicate
  the request.
