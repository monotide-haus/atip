# D67. MCP tools stay grouped by effect

Date: 2026-12-22 · Version: 2.0 (draft) · Where: `spec/ATIP-0040-mcp-tools.md` (1), unchanged; closes C18 of
`proposals/spec-split.md` and O2 of `proposals/standards-alignment.md`

The owner was asked (decision queue, 2026-12-22):

> ATIP의 MCP 도구를 지금처럼 효과(읽기, 쓰기, 파괴)로 묶는 것으로 확정할까요?

He first asked back:

> 아니 이거 재설계하지 않았냐?? 그.. cli 랑 http 랑 모양 맞추기로??

The answer was that he had: [D54](D54-one-declaration-three-surfaces.md) folds one declaration into three surfaces, so an
operation has the same name and the same input document on the CLI, on HTTP and in MCP. On MCP the name is the `operation`
value of one of three tools. He then approved the recommendation and added no words.

What it settles:

- The server exposes at most three tools, `read`, `write` and `destructive`, as [D50](D50-mcp-umbrella-tools.md) and
  [D56](D56-mcp-operation-enum.md) say. No text of a specification changes.
- The other choice was a tool per domain, such as one for all operations on members. One tool would then hold reads and
  destructive operations together, and a host could not allow the first and ask before the second by the tool's name.
- The proposal had left the choice open until both groupings were measured by one script on real sessions. That
  measurement was not made; the ground is the permission a host can give per tool.

The specifications that name the three tools no longer wait for this question to leave `draft`.
