# D60. A minor of `atip/2` is a fixed list of specification revisions

Date: 2026-12-03 · Version: 2.0 (draft) · Where: `spec/ATIP-0004-versions.md`, `scripts/specs.ts`

The owner was asked (decision queue, 2026-12-03):

> 문서마다 revision이 생긴 뒤에, 도구가 선언하는 meta.contractVersion("2.0")은 무엇을 가리키게 하겠소?

and chose the option:

> minor = 번호 문서 revision의 고정 목록

His words:

> 응 위처럼하자. 결국그 ecmascript 도 a2a 프로토콜같은것도 규약들의 리비전이잖아.

The option as put to him: "`atip/2` of `2.0`" is a list of which revision of which document; a tool declares one string,
as it does today; the conformance claim (`ATIP 2.0 CLI L2`) stays; the wire and the implementations do not change; when a
document is revised, a new minor (`2.1`) must be issued before a tool can declare it. It rests on
[D58](D58-spec-split.md) choice (a), which named the same list as the atip owner agent's choice; this ruling is the
owner's, and replaces it.

What it settles: a minor of `atip/2` is a fixed list of specification revisions, each written `<ID>@<revision>`. A tool
declares the minor (`meta.contractVersion`, `"2.0"`), never the list. A new revision of a specification enters a list only
in a new minor, and the list of a minor differs from the one before it only by revisions whose changes the PATCH or
MINOR bullets of `ATIP-0004` 2.1 allow. `ATIP-0004` states it (2.1 and section 5); nothing on the wire changes.

**The atip owner agent's choice, which the owner may change.**

- **Where the list lives.** The list of a closed minor is written in `spec/ATIP-0004-versions.md` section 5, by the
  revision of `ATIP-0004` that closes the minor, and never changes. The list of an open minor (today `2.0`) is generated
  by `scripts/specs.ts` from the headers of the specifications whose `wire` is `atip/2` into `spec/MINORS.md`, beside
  `spec/INDEX.md` and `spec/CHANGES.md`, and the check fails when it differs. `ATIP-0000` is not in a list: its `wire` is
  `none`. No minor is closed yet.

One question is open, for the owner. The text of `ATIP-0004` 2.1 still reads "specification versions are `MAJOR.MINOR.PATCH`" and
still has its PATCH bullet. Whether the contract keeps a patch number now that each specification has a revision of its
own (`MAJOR.MINOR`, `ATIP-0000` 6.1), and what the string `2.0.0-draft` (the status line of `spec/core.md`, the annexes
and the bindings, the README, the changelog and two proposals) names, is not settled by this record. Nor is when the minor `2.0` closes, or what status its specifications must have
by then; that bears on the release of the packages, which declare `2.0`.

Amended by [D61](D61-release-as-draft.md) (2026-12-03): the owner ruled when the minor `2.0` closes (when its specifications are `candidate`) and that the packages are released before that.

Amended by [D62](D62-no-patch-number.md) (2026-12-03): the owner ruled that the contract has no patch number; the PATCH bullet this record names is gone from `ATIP-0004` 2.1.
