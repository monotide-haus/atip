# D50. The MCP binding serves umbrella tools, one per effect

Date: 2026-12-01 · Version: 2.0 (draft) · Where: `spec/2/binding-mcp.md`, replacing the MCP rows of D49

> mcp 에 명령 하나하나하나 추가하면 mcp 가 금방 더러워지니까 umbrella mcp command 하나에 다 묶어줄 수 있나?
> (2026-10-28, about the team's CLI tool)

> 응 안돼 그건 atip 이 잘못 설계한거야. mcp 도구는 그렇게 늘리면 컨텍스트를 미친듯이 먹는데 절대 안되지. 엄브렐라,
> 캐노니컬 방식이 맞아
> (2026-12-01, to the owner agent of the team's CLI tool, about the atip/2 proposal's one MCP tool per operation)

The owner rejected one MCP tool per operation. A tool's `tools/list` is loaded into every session's context. A
catalog of hundreds of operations would cost that context on every session.

The MCP binding therefore serves **umbrella tools** in the **canonical** form:

- Each tool takes `{operation, arguments}`.
- `operation` is the same operation id the CLI and HTTP bindings use.
- `arguments` is the operation's input document.
- The tool set is fixed and small. Its descriptions are a line or two.
- Discovery goes through the `schema` operation, never through `tools/list`.

The atip owner agent added one detail, its own choice under the owner's delegation, which the owner may change: the
umbrella is split by effect into exactly three tools, `read`, `write` and `destructive`. Each
tool serves only the operations of its effect and carries that effect's annotations:

- `read` sets `readOnlyHint`.
- `write` sets `destructiveHint: false`.
- `destructive` sets `destructiveHint: true`.

The split keeps what one tool per operation gave hosts: a host can allow reads without asking and gate destructive
acts per tool. A single umbrella tool would lose that. Three tools cost a few lines of context. That owner agent named this
loss when relaying the owner's words.

An operation called through the tool of another effect is refused with `INPUT_INVALID`, reason `WRONG_TOOL`.

Amended by D56 (2026-12-02): each tool names the operations it serves in an `enum`; the tool set is at most three, and `tools/list` grows by the operation names. What an operation takes is still found through `schema`.
