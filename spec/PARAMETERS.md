---
prefix: ATIP
home: spec/
parties: [tool, caller, host, checker]
implementations: 2
registries: [catalog-rules, cli-flags, conditions, core-codes, http-status, meta-members, reasons, reserved-arguments, unknown-values]
gaps: []
unset: [deprecation-window, admissions, implementations-other-parties]
---

# Parameters of atip

This document states what `ATIP-0000` 9 asks every repository to state. It has no number. `ATIP-0000` 9 makes the
parameters document the specification numbered `0000` in every repository but the one that holds the grammar, and
`ATIP-0000` 2.2 makes `0000` the grammar and nothing else in that one; it does not say where that repository keeps its own. atip keeps
them here. This file is not a specification: it has no header, no status and no revision entry, and `scripts/specs.ts`
reads its front matter.

A parameter that no agreement, no section of `ATIP-0000` and no recorded decision of this repository fixes is not set,
and this document says so. Nothing here is a guess. `scripts/specs.ts` accepts an unset parameter only while no present
specification needs it (the last section).

## 1. Prefix and home

The prefix is `ATIP` (`ATIP-0000` 10). The home is `spec/`: a specification is `spec/ATIP-NNNN.md` or
`spec/ATIP-NNNN-<slug>.md` (`ATIP-0000` 2.5), beside `spec/INDEX.md`, `spec/CHANGES.md`, `spec/MINORS.md`,
`spec/LEVELS.md` and `spec/registries/`; `spec/STATUS.md` is generated there on demand and is not tracked.

## 2. Owner, editor and approver

The three roles are those of `ATIP-0000` 1.

| Role | Who |
| --- | --- |
| Owner, the party answerable for the specifications and contracts of the repository | The atip owner agent |
| Editor, the party that merges specifications and gives their numbers, acting for the owner | The owner: the two are one party, which `ATIP-0000` 1 allows |
| Approver, the party whose recorded decision `ATIP-0000` 8 requires | journey, the person who owns the repository. The decision is a file under `decisions/`, cited by the revision entry in `decision` (`ATIP-0000` 8.2) |

## 3. Parties

`binds` names one or more of:

| Party | What it is |
| --- | --- |
| `tool` | A program that serves operations and describes them in the contract |
| `caller` | An agent or a program that calls a tool and reads its answers |
| `host` | The program that connects a model to an MCP server and acts on what the server declares. Only a specification of the MCP binding binds it |
| `checker` | A program that checks a tool against the contract. No specification binds it yet |

## 4. Acceptance

A specification becomes `stable` by the conditions of `ATIP-0000` 7. The number of independent implementations per
bound party, where that party exists, is:

| Kind of specification | Independent implementations |
| --- | --- |
| A specification of the wire `atip/2`, for the party `tool` | 2: the TypeScript package (`packages/atip`) and the Rust crate (`crates/atip`) |
| For the parties `caller`, `host` and `checker` | Not yet set |

## 5. Registries

Each registry is a data file `spec/registries/<name>.json`, validated by `spec/registries.schema.json`
(`ATIP-0000` 5.3). None is generated: the contracts are in the tables of `spec/` and the code carries no declaration of
most of them. Each file names the table, list or rules of `spec/` it was taken from (`source`), and `scripts/specs.ts`
refuses a row that disagrees with it. `conditions` and `core-codes` also name the declaration in
`packages/atip/src/codes.ts` that carries their names (`declared-in`), and the check refuses a name there that has no
row. A row names the specification that owns it by the slug of the proposal `proposals/spec-split.md` until that
specification has its number, and the place of the contract in `spec/` today in `anchor`.

| Registry | Rows | Taken from |
| --- | --- | --- |
| `reserved-arguments` | 15 | `ATIP-0019` 4.1 |
| `meta-members` | 15 | `ATIP-0001` 1.5 |
| `conditions` | 16 | `ATIP-0002` 2.2 |
| `core-codes` | 12 | `ATIP-0002` 4.1 |
| `reasons` | 26 | `ATIP-0002` 4.3 |
| `unknown-values` | 9 | `ATIP-0005` 1.1 |
| `cli-flags` | 19 | `ATIP-0033` 4 |
| `http-status` | 23 | `ATIP-0014` 3 |
| `catalog-rules` | 17 | `ATIP-0002` 7, `ATIP-0008` 4, `ATIP-0018` 2, `ATIP-0019` 8, `ATIP-0022` 7, `ATIP-0023` 2, `ATIP-0025` 4, `ATIP-0029` 2, `ATIP-0030` 7 and `ATIP-0031` 7 |

## 6. Deprecation windows

Not yet set, for any stability level.

## 7. Admissions reserved for the approver

Besides what `ATIP-0000` 8.2 names (an incompatible change to a contract that was ever stable, and its withdrawal): not
yet set.

## 8. Gaps in the numbers

None.

## 9. Extension members of a header

A header may carry members whose name begins with `x-` (`ATIP-0000` 3.6). atip uses one:

| Member | Value | Present when |
| --- | --- | --- |
| `x-level` | `L0`, `L1` or `L2`: the conformance level of the body of the specification, which is every sentence of it that does not say "At Lx". A sentence of another level says so with the words "At L0", "At L1" or "At L2". `spec/LEVELS.md` is generated from both | The specification's `wire` is not `none` |

## 10. What the check does with an unset parameter

`scripts/specs.ts` lists the parameters above that are not set in the front matter of this file (`unset`) and refuses
each one in the first state in which a present specification needs it: the deprecation window, once a specification is
`deprecated` or `withdrawn`; the admissions and the implementations of the other parties, once a specification is
`stable`. Every present specification is a `candidate`.
