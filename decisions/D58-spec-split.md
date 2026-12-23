# D58. `spec/` is divided into 55 numbered specifications

Date: 2026-12-02 · Version: 2.0 (draft) · Where: `proposals/spec-split.md`, `spec/PARAMETERS.md`, `spec/registries/`, `scripts/specs.ts`

The owner was asked (decision queue, 2026-12-02):

> spec 여덟 파일을 단일 책임 기준으로 나눈 목록(55개)을 이대로 확정하고 번호 부여를 시작해도 되겠소?

and chose the option:

> 55개로 확정

He approved without words. The question rests on [D57](D57-numbered-specifications.md): one protocol to a number, by
single responsibility, and a number given when a document merges as a `draft`.

What it settles:

- **The list.** The 55 specifications of `proposals/spec-split.md` section 3 stand, each with the slug, the sections it
  takes, its level, its `requirement` and its `binds` that the table gives. A specification of six lines is a number of
  its own when it passes the replacement test (`spec/ATIP-0000.md` 1.1).
- **The order.** Numbering starts. Each specification takes its number when its pull request merges, in the order of
  section 6 of that proposal. The pull request that records this decision
  numbers nothing and moves no section of `spec/`: it adds what every numbered specification needs first, which is the
  parameters document `spec/PARAMETERS.md`, the registries in `spec/registries/`, and the check of `spec/ATIP-0000.md` 11
  in `scripts/specs.ts`.
- **What stays open.** The level of the five specifications of the proposal's contradiction C3 and the `requirement` of
  `paging` (C12) are decided in the pull requests of those specifications. The parameters that no agreement of the three
  owners, no section of `ATIP-0000` and no decision fixes (the deprecation windows, the admissions reserved for the
  approver, the implementations of the parties other than `tool`; the editor is named by [D59](D59-editor.md)) are left unset in `spec/PARAMETERS.md`, and
  the check refuses each in the first state in which a present specification needs it.

The next choices are the atip owner agent's, and the owner may change them. Questions 1, 2, 4 and 5 of section 9 of
`proposals/spec-split.md` had a recommendation and no answer in words; the owner's approval of the list is read to
approve those recommendations. Question 3 (a feature of six lines is a number of its own) is answered by the list.

- **(a) What `meta.contractVersion` names.** It keeps naming the minor of `atip/2` (`"2.0"`). A minor is a fixed list
  of `<ID>@<revision>`, one pair for each specification it contains, kept by the specification of versions. The wire does
  not change: a tool still declares one string, and a claim still reads `ATIP 2.0 CLI L2`.
  *Amended 2026-12-03 by [D60](D60-minor-is-a-list-of-revisions.md): the owner ruled on this question, and where the
  list is kept is D60's choice.*
- **(b) Level.** Each specification states its level (`L0`, `L1` or `L2`) in its header, as the extension member
  `x-level`, when its `wire` is not `none`. The table of levels in `spec/core.md` 3.2 is generated from the headers.
- **(c) A conditional mention is not a dependency.** A mandatory specification that names an optional one only in a
  conditional sentence does not list it in `depends`.
- **(d) Parties.** `binds` names `tool`, `caller`, `host` or `checker`. `host` is bound only by the specifications of
  the MCP binding, where it acts on what the server declares. `checker` is bound by none until the fixture and the
  report of the checker are proposed as a specification, which this division does not do.

Amended by [D63](D63-level-is-per-sentence.md) (2026-12-03): the owner ruled that a conformance level is stated per sentence; the header of choice (b) names the level of the body of the document, and a sentence of another level says "At Lx".
