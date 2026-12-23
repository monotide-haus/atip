---
id: ATIP-0056
title: Short forms of identifiers
status: candidate
requirement: optional
binds: [tool]
wire: atip/2
depends: [ATIP-0002@4.1, ATIP-0007@1.2, ATIP-0019@4.1]
conformance: spec/coverage.json
implemented-in: [packages/atip, crates/atip]
x-level: L1
revisions:
  - {rev: "1.0", date: "2026-12-24", class: major, author: atip-COL, reviewer: SpecTextReview, status: candidate, summary: "first draft: one eight-digit form in which text shows long identifiers, and arguments that accept it"}
---

# ATIP-0056: Short forms of identifiers

This specification defines, in the `atip/2` contract, the one short form in which a tool shows a long identifier in text, and how an argument accepts it. It is of the minor `2.1`: its rules bind a tool that declares that contract version (ATIP-0004 2.4).

The key words MUST, MUST NOT, REQUIRED, SHOULD, SHOULD NOT, RECOMMENDED, MAY and OPTIONAL are to be read as in BCP 14 (RFC 2119, RFC 8174) when, and only when, they appear in all capitals.

## 1. The short form

1.1. **What has one.** A **long identifier** is a value of more than 16 characters that a machine made to name one thing: a
commit's object name, a content digest, a UUID, a ULID, or such a value after a prefix that names its kind (`ord_…`). An
identifier that a person chose or can read (`41`, `release-2026-12`) has no short form, and neither has a secret, which text
never shows (ATIP-0006).

1.2. **How it is made.** The short form is eight lower-case hexadecimal digits:

- A **hash**, that is, 40 or more hexadecimal digits, alone or after `sha1:`, `sha256:`, `sha384:` or `sha512:`, has the
  first eight of its own digits, in lower case and without the algorithm.
- Any other long identifier has the first eight digits of the SHA-256 of its text, in UTF-8, exactly as the tool writes the
  identifier in JSON.

A UUID version 7 and a ULID begin with a time, so the first characters of two of them made close together are the same;
their digest has no such order. Nothing has to be stored: whoever has the identifier computes its short form.

| Identifier | Short form |
|---|---|
| `9aa983dacc19048d72431aefe9e3b965a2970fb8` | `9aa983da` |
| `sha256:be4de02cd338c8db350f57add0c605f8fe90627c35ffc74c379c8b24e83b79ff` | `be4de02c` |
| `01MAHRTKSYFPGMJBTW981AQCCK` | `5ad569a6` |
| `ord_01a29dde-3b1c-7c44-9f0e-5d2b8a7c1e90` | `c6edb0b7` |

1.3. **Longer where two are alike.** The digits after the eighth are those that follow in the same hash or digest. Where one
text shows two identifiers whose short forms are equal, it shows as many more digits of both as tell them apart. One hash
written with and without its algorithm is one identifier.

## 2. Where it is shown

2.1. Text that is read rather than parsed SHOULD show a long identifier in its short form: the text output of the CLI,
`message`, `hint` and `reason` texts, warnings, and what the tool writes into other systems for people to read. A text that
shows a long identifier shortened in any way MUST show it in the form of section 1.

2.2. JSON carries the whole identifier: `data`, `meta` and the members of `error` that hold a value, and the arguments of a
step in `meta.next`. A command line that text output shows for a step MAY give the short form where the argument
accepts it (section 3).

## 3. Accepting it

3.1. An argument that names a stored thing by a long identifier SHOULD accept, besides the whole identifier, eight or more of
its digits (1.2, 1.3), in either case of letters. The whole identifier always wins: digits are looked up only when no
identifier equals the value. The argument's `description` says that it takes digits, and its domain (ATIP-0020) admits
them. Digits are no lasting name: once the thing they were shown for is gone, or before it is there, they may fit
another, so whatever keeps a name keeps the whole identifier.

3.2. A tool that accepts digits resolves them at step 4 of ATIP-0024 1.1, where objects are resolved: after the caller is
authenticated and the input document validated, and before anything decides on the argument, so that whether the caller
may act, the resolved context, the reservation of an `idempotencyKey`, a plan and a `cursor` are of the whole
identifier. The tool MUST look for the digits only among what that caller may see. The normalised arguments hold the
whole identifier, so that a `planDigest`, the fingerprint of an
`idempotencyKey` and a `cursor` are the same whichever form the caller gave. Once the thing is gone, digits may fit
nothing, or another thing. Every step the tool writes into `meta.next` MUST carry the whole identifier, and a caller
SHOULD give it in a request that it may send again.

3.3. Digits that fit more than one thing the caller may see are refused before any effect with `INPUT_INVALID`, reason
`INVALID_VALUE`. `expected` lists, for each of those things, digits long enough to tell it from the others the caller may
see. The tool MUST NOT choose one. Digits that fit nothing, or only things the caller may not see, are answered as an
unknown identifier is.

3.4. A short form finds a thing; it proves nothing about it. A comparison that decides whether content is unchanged or a
caller is entitled (`planDigest`, a signature, a pinned dependency, a credential) MUST compare whole values.
