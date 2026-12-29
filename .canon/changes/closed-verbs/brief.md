---
touches: []
---

# The verbs of a collection are closed and its name is plural

Source: spec/ATIP-0018-operations.md#1-operation-identity-collections-and-verbs

## Materials

- [ATIP-0018, section 1](spec/ATIP-0018-operations.md#1-operation-identity-collections-and-verbs): the standard and common verbs and the names of collections.
- [ATIP-0022, section 3](spec/ATIP-0022-catalog.md#3-tree): the words a tool declares.
- [D77](decisions/D77-closed-verbs.md): why the list is closed, and the outside precedents.

## Intent

A caller that meets a new tool reads its verbs first. Any word can be a verb today, so one act has a different word in
each tool, and the caller reads every summary to learn what a word means.

## Desired outcome

==**A caller knows what a verb means without reading summaries.**== A verb is in a closed list, is a listed verb with a
noun, or is declared by the tool with its meaning.

## User flow

User names: `L1.names`, `atip check`, `tree.verbs`, `singular`, `like`, `meaning`, `why`, `get`, `list`, `search`, `--static`, `--spec`

- **F1:** The author of a 2.1 tool runs `atip check` without a deep run → sees `L1.names` → a wrong verb or name
  ==**fails the level**== and the failure says which word to use.
- **F2:** The author of a 2.0 tool runs the same check → sees an advisory → the level is still met.
- **F3:** The author declares a word of the tool's own → callers read it in the tree with what it means.
- **F4:** The author defines a tool with the Rust or TypeScript library → a 2.1 tool with a wrong name is refused there.

## Step detail

### F1 Judge the names of a 2.1 tool

==**The check reads the tree alone**==, so it runs by default, with `--static` and with `--static` and `--spec`. The
shape of `search` and what a change of state answers are judged where the operation documents are read.

### F2 Advise a 2.0 tool

A tool that declares 2.0 has the same names judged. A wrong one is reported and does not change whether the level is met.

### F3 Declare a word

A declaration names the word, the nearest listed verb as `like`, its `meaning` and `why` a listed verb would lose
something. A listed word, a replaced word, a standard verb with a noun, a word declared twice and a word no operation
uses are refused.

### F4 Refuse in the libraries

The libraries refuse where the tool is defined. A tool that declares 2.0 is defined as before.

## Acceptance

- **F1:** ==**every form of verb and name passes**==. The forms are standard, common, compound and declared verbs,
  irregular plurals and singletons with a plural name. Failure path: `show` fails and says `get`.
- **F2:** a 2.0 tool with a wrong verb meets the level. Failure path: the same names in a 2.1 tool do not.
- **F3:** a declared word with its four members passes. Failure path: a declared listed word is refused with that verb.
- **F4:** a 2.1 tool with right names is defined. Failure path: with a wrong one it is refused.

## Questions and assumptions

- **Assumption:** `search` keeps the wire form of an action of the collection, so declaring 2.1 changes no route.
- **Assumption:** a 2.0 tool is advised and not failed, because its minor is closed and takes no new requirement.

## Out of scope

- The verbs of operations that belong to no collection.
- Judging whether a noun after a common verb is a part of the item.
