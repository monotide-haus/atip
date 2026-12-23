# D46. Scope beyond the CLI: MCP and HTTP API under one convention

Date: 2026-11-30 · Version: 1.6.2 · Where: none yet (direction only)

> cli 를 넘어 mcp, api 를 한 규약으로 하게하는 프로토콜로 발전시킬꺼라고.

ATIP will grow beyond the command line into one protocol for the CLI, MCP and an HTTP API: one convention, so that a caller that knows it can use a tool over any of the three transports. This is a direction only. The design is pending, and the spec of 1.6.2 still defines the command-line transport alone; no rule, member or document kind is added. The new name (D45) says what the protocol is for.

The owner confirmed this on 2026-12-01. Asked how to structure it, the owner chose `atip/2`, split into a core and bindings, as
CloudEvents splits its core from its HTTP and Kafka bindings. The core holds operations, the input document, the
envelope, error conditions, effects, preview and commit, paging, accepted work, streams and the self-description. The
bindings are the CLI (argv, exit status, stdout), HTTP (method, route, a status per condition) and MCP (`tools/list`,
annotations from effects, `structuredContent`, `isError`). `next` and `hint` name an operation and its arguments in
place of a command line. The move is a clean cutover with no second path: canon, lute and `atip-check` move with it.
