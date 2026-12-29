---
id: ATIP-0020
title: Argument domains
status: candidate
requirement: optional
binds: [tool]
wire: atip/2
depends: [ATIP-0019@4.1]
registers: [catalog-rules]
conformance: spec/coverage.json
implemented-in: [packages/atip, crates/atip]
x-level: L1
revisions:
  - {rev: "1.0", date: "2026-12-03", class: major, author: atip-COL, reviewer: Spec2Review, summary: "first numbered draft: the keywords and patterns a tool may declare as the domain of an argument, moved from Annexes V and S without a change of rule"}
  - {rev: "1.1", date: "2026-12-23", class: minor, author: atip-COL, reviewer: CloseReview, status: candidate, summary: "candidate: every MUST names its check in `spec/coverage.json`, or the reason why no program can judge it"}
  - {rev: "1.2", date: "2026-12-30", class: minor, author: atip-COL, reviewer: PendingReview, summary: "2.1: a `json` domain may bound how many entries a list takes, with `minItems` and `maxItems` (2)"}
---

# ATIP-0020: Argument domains

This specification defines, in the `atip/2` contract, which restrictions of an argument's value a tool may declare so that both sides check them the same way: keywords and patterns.

The key words MUST, MUST NOT, REQUIRED, SHOULD, SHOULD NOT, RECOMMENDED, MAY and OPTIONAL are to be read as in BCP 14 (RFC 2119, RFC 8174) when, and only when, they appear in all capitals.

## 1. Domains

1.1. A `domain` (ATIP-0019 5.1) states every restriction
of an argument's own value, beyond its `valueType`, that the operation enforces without reading state. It is a subset
of JSON Schema draft 2020-12 that tools and callers can check locally across engines. Why each restriction exists, and
the cross-engine evidence: `scripts/regex-cases.json`.

## 2. Keywords

| `valueType` | Keywords |
|---|---|
| `integer`, `number` | `minimum`, `maximum`, `exclusiveMinimum`, `exclusiveMaximum`, `multipleOf` (positive) |
| `string`, `path` | `minLength`, `maxLength`, `pattern` |
| `json` | the keywords of both rows above, and `type`, `enum`, `const`, `properties`, `required`, `additionalProperties`, `items`, and in `2.1` `minItems`, `maxItems`; inside `properties`, `items` and `additionalProperties` the same profile applies again; `enum` and `const` take scalar values only |
| `boolean`, `enum` | none |

Besides these, a domain MAY carry the annotations `title`, `description`, `$comment` and `format` (including
`format: "cel"` on a `string` argument that holds a Common Expression Language condition stored and evaluated by the
tool, alongside standard JSON Schema formats such as `"date"` and `"date-time"`). No other keyword is allowed (no
`$ref`, `anyOf`, `oneOf`, `allOf`, `not`, `if`). The check is structural: a `properties` member *named* `$ref` is
allowed. `format` asserts nothing; an operation that refuses values not in a format (such as an invalid CEL expression)
declares a validator (ATIP-0023 1.1). A stateless check outside this profile is a validator, never a
precondition.

`minItems` and `maxItems` are those of JSON Schema: non-negative integers, the fewest and the most entries a list takes.
They are OPTIONAL members of the minor `2.1`: a tool that states one declares `2.1` (ATIP-0004 2.4). A list outside them
is a value outside its domain (`INPUT_INVALID`, reason `INVALID_VALUE`). They bound a list inside a `json` value; no
keyword bounds how many values a `repeatable` argument takes.

## 3. Patterns

A `pattern` is `^`, a body, then `$`. The body is an I-Regexp (RFC 9485) with no `|` outside parentheses (write
`^(core|lead)$`), no `.`, no `^` or `$` outside a character class, no `\-` outside a class, and no `&&` or `~~`
inside a class. The body MAY also use `\p{White_Space}` and `\P{White_Space}`, outside and inside a class: a code
point that has, or does not have, the Unicode binary property `White_Space`. A value satisfies the pattern when the
body matches the whole value. The pattern MUST compile with the Rust `regex` crate's default limits (compiled size
10 MiB, nesting depth 250); a length limit is written as `maxLength`.

`White_Space` is the one addition to I-Regexp, whose `\p{…}` names only general categories. White space is not a set
of general categories (it takes code points from Zs, Zl, Zp and Cc), and the shorthand that means it in one engine
means something else in another: Rust's `\s` is `White_Space`, while ECMAScript's adds U+FEFF and leaves out U+0085.
Rust `regex` and ECMAScript with the `u` flag both read the name `White_Space`, so a caller hands the pattern to its
engine unchanged. Only this spelling is in the profile, not an alias (`WSpace`, `space`) or a loosely matched name.
`\s`, `\S` and the other multi-character escapes stay outside it: a JSON Schema validator would read them with its own
engine's meaning, without any sign that the meaning differs. A caller skips the check of a pattern outside its own
profile while the tool still enforces it (ATIP-0005 1.1).

The common intent "one non-empty line with no leading or trailing white space" is, in JSON,
`"pattern": "^\\P{White_Space}([\\P{White_Space}\\p{Zs}\\t]*\\P{White_Space})?$"`. The first and the last character
are not white space; each character between them is not white space, or is a space separator (Zs) or a tab.
`White_Space` is Zs, the tab, and the line terminators LF, VT, FF, CR, U+0085, U+2028 and U+2029 (the mandatory line
breaks of UAX #14), so the class admits every character except those seven. U+FEFF is not white space and may stand
at either end. A length bound is added as `maxLength`.

Under these restrictions ECMAScript with the `u` flag (as JSON Schema validators read it) and the Rust `regex` crate
accept the same values, up to the Unicode version of each engine's `\p{…}` tables (its general categories and its
`White_Space`). A caller does not assume that its own engine proves a tool accepts a recently assigned character.

## 4. Defaults, `in` values and domains in the catalog

4.1. **Defaults, `in` values and domains.** An `enum` default is in `possibleValues`; an `in` value in a
   constraint is a valid value of its argument within its `domain`, never on a `boolean` argument (or one with
   `cli.count`); a `domain` keeps to its `valueType`'s profile and bounds (sections 2 and 3) and holds for any
   non-null default.
