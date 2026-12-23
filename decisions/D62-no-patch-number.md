# D62. A contract version of `atip/2` is `MAJOR.MINOR`: there is no patch number

Date: 2026-12-03 · Version: 2.0 (draft) · Where: `spec/ATIP-0004-versions.md` 2.1, `README.md`, `CHANGELOG.md`, the status lines of the files the numbered specifications replaced

The owner was asked (decision queue, 2026-12-03):

> 문서마다 revision이 생긴 지금, atip/2의 'MAJOR.MINOR.PATCH'에서 PATCH와 '2.0.0-draft'라는 표기를 어떻게 하겠소?

and chose the option:

> PATCH를 없앰: 계약 버전은 MAJOR.MINOR

He added no words. The option as put to him: the PATCH bullet leaves `ATIP-0004` 2.1, which says instead that an
editorial change changes no minor; the notation `2.0.0-draft` is replaced by the status each specification has; the wire
and the implementations do not change. The two options he did not choose were to keep the patch number, defining anew
what raises it, and to decide when the old files are cleared.

What it settles:

- A contract version of `atip/2` is `MAJOR.MINOR`. A tool declares it as it did, `meta.contractVersion` `"2.0"`; nothing
  on the wire changes, and no implementation read or compared a patch number.
- `ATIP-0004` 2.1 has no PATCH bullet. A change that alters no rule is editorial (`ATIP-0000` 6.2): it changes no
  revision of a specification, so it changes no list of a minor ([D60](D60-minor-is-a-list-of-revisions.md)) and no
  minor.
- Nothing is called `2.0.0-draft` any more. What was one document with one version is the numbered specifications, each
  with its own `status` (`draft` today, [D61](D61-release-as-draft.md)) and revision.

The next point is the atip owner agent's choice, which the owner may change. The revision of `ATIP-0004` that makes the change is
`3.0`, class `major` by `ATIP-0000` 6.2 (it removes a term of the specification), though no tool or caller can observe
it.
