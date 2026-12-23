# D54. One declaration folded into three surfaces; existing tools follow

Date: 2026-12-01 · Version: 2.0 (draft) · Where: `proposals/standards-alignment.md`, then `spec/`; replaces the HTTP
and naming parts of D49

> 오키. MCP Tasks 다 지원할껄 cc, omp, codex, pi 다.

> 기존 구현체들은 미안하지만 atip 이 크게 나아가는거니 알아서들 따라와야지 [사내 도구들] 기타 등등.

The owner read `proposals/standards-alignment.md` and its ten decisions, and accepted the design.

- **The design.** An operation is declared once as `{collection}.{verb}` with one input document. Each surface is a
  mechanical fold of that declaration: a resource-shaped URL on HTTP, the words on the CLI, and the `operation` value
  of the three MCP tools.
- **MCP Tasks** are part of 2.0. The owner expects Claude Code, omp, Codex and pi to support them.
- **Existing tools follow.** The team's CLI tool, another tool of the team and the others move to the new form. atip does not bend to their current
  spelling. This covers plural collection words on the CLI, `sort` as `["-field"]`, and `--where` in place of
  `--filter`.

The owner did not answer one point of the
proposal's decision 5, so the atip owner agent chose, and the owner may change that choice. A preview of a destructive operation and a dry run answer
`200`, not the proposal's `202`. `data.committed: false` tells a preview from an act. `202` then means one thing
only: work was accepted and continues.
