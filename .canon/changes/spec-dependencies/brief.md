---
touches: []
waive:
  - rule: prose.code-citation
    section: brief
    reason: "section numbers, member names and check names are what this change settles"
  - rule: prose.code-citation
    section: intent
    reason: "header members are contract terms"
  - rule: prose.code-citation
    section: outcome
    reason: "header members are contract terms"
  - rule: prose.code-citation
    section: flow
    reason: "header members are contract terms"
  - rule: prose.code-citation
    section: detail
    reason: "the specification text and the check conditions are what these steps settle"
  - rule: prose.code-citation
    section: acceptance
    reason: "fixture and member names are the inputs a reader needs to run the check"
  - rule: prose.code-citation
    section: questions
    reason: "member names are contract terms"
  - rule: prose.parenthetical
    section: detail
    reason: "the parentheses are citations inside quoted specification text"
  - rule: prose.length
    section: detail
    reason: "holds the compared designs, the proposed text, the revision classes and the row-by-row closure"
  - rule: prose.length
    section: brief
    reason: "the excess is the tables of Step detail"
---
# State the dependencies between specifications, cycles included

Source: proposals/spec-split.md section 4.1 and section 8, rows C5, C13 to C19 and C21 to C23; spec/ATIP-0000.md; decisions/D57-numbered-specifications.md, decisions/D58-spec-split.md.

## Intent

Each ATIP specification lists in `depends` what it cannot be read without. Some lists are incomplete, because the split treated the merge order as the order of dependencies. ATIP-0000 does not say what two specifications that need each other do. It does not say how to tell a dependency from a mention either, so the open rows count both. No specification named in those rows can leave `draft`.

## Desired outcome

- ==**Every dependency between specifications is in `depends`, and specifications that depend on each other change status together.**==
- A `stable` specification still rests on nothing below `stable`.
- One written test separates a dependency from a mention.
- The repository check refuses a group with mixed statuses and a dependency on an old major revision.
- One group remains: ATIP-0018, ATIP-0019 and ATIP-0022.
- Nothing on the wire changes.

## User flow

1. F1 An editor sees two specifications cite each other → applies the test and the group rule of ATIP-0000 → knows what `depends` lists and which specifications move together.
2. F2 An editor changes a status or a dependency → runs the specification check → sees ==**the group and the member that breaks the rule**==.
3. F3 A reader opens ATIP-0025 or ATIP-0034 → sees each rule once, where it binds → needs no specification that depends on the one being read.
4. F4 A reader opens a core specification → sees rules that name no binding → follows the binding's own specification for the rest.
5. F5 An HTTP implementer looks up `Accept-Query` on a `401` → sees one answer in ATIP-0014 and ATIP-0037 → sends none.
6. F6 An editor opens a header → sees every dependency at its current revision → knows what to read first.
7. F7 The owner opens the list of contradictions → sees what closed each row → answers the one question left.

## Step detail

### F1 The rule in ATIP-0000

A count of the texts gives 582 citations in 339 pairs of specifications: 145 pairs are dependencies and 194 are mentions. The dependencies form three cycles.

| Cycle | Clauses that make it |
|---|---|
| ATIP-0018, ATIP-0019, ATIP-0022 | 0018 1.2, 1.5 and 2 rule 1 rest on the catalog documents. 0019 3.1, 5.1 and 8 rule 3 rest on the full argument set, the shared arguments and the `schemas` answer. 0022 3.1, 4.1, 5.1 and 6.1 rest on both |
| ATIP-0025, ATIP-0040 | 0025 3 takes the tool `read`; 0040 4.1 takes the catalog of a binding |
| ATIP-0034, ATIP-0047 | 0034 3.2 step 1 takes a refusal of 0047 1.1; 0047 1.1 and 2.2 rest on 0034 |

If every edge the rows call real is counted, one cycle holds 30 specifications.

| Design | Gives | Costs |
|---|---|---|
| Move the definitions | No cycle and no new rule | The argument set, the shared arguments and the catalog rules change documents. The next shared rule can close a cycle again |
| Merge the three | No cycle | One document of 43 KB. ATIP-0000 1.1 forbids it: a change to one protocol would replace all three |
| Note a dependency on a lower status | No waiting | A `stable` specification would rest on a `draft`, which ATIP-0000 3.5 forbids |
| **Group, recommended** | The texts stay where they are read | The members wait for each other. ATIP-0000 changes, so two other owners acknowledge it |

| Body | Practice |
|---|---|
| IETF | RFC 2026 4.2.4: a standard normally does not depend on a lower maturity level. RFC 3967 and RFC 4897 allow a noted exception. Documents that cite each other normatively form a cluster and are published in order or together |
| W3C | Its guide on normative references weighs stability and schedule. Parallel work on a similar schedule rarely raises concern |
| ISO and IEC | Directives Part 2, 10.2: a normatively referenced document has reached at least the enquiry stage |

The group follows the IETF cluster, and the test follows RFC 3967 1.1. ATIP-0000 section 3 takes this text:

> 3.8. **Dependency or mention.** A citation of another spec is a dependency when deleting it would lose an obligation or the meaning of a rule. It is a mention in three cases: the citing text states the rule in full; the citation only says where the rule is; or the clause applies only to a party that offers something the citing spec does not require. `depends` covers every dependency, directly or through a spec it lists, and no mention.
>
> 3.9. **Groups.** Specs of one repository that depend on each other, directly or through others, are a group. A group is read from `depends` and declared nowhere. Its members that are `draft`, `candidate` or `stable` have one status. One change moves them all, and each meets the gate of section 4 itself.
>
> 3.10. **The revision named.** A dependency in the same repository names a revision that spec has reached. From `candidate` on, it names the current MAJOR. A change of `depends` alone is editorial.

A `stable` member is replaced as ATIP-0000 6.3 says. The successor depends on the other members and becomes `stable` alone, because they still name the old one. They then name the successor in an editorial edit.

### F2 The check

R3 of ATIP-0000 11 gains two refusals, and the seven rules stay seven:

- a group whose `draft`, `candidate` and `stable` members differ in status, with each member and its status;
- a revision that 3.10 forbids, with the revision named and the current one.

The check computes groups from the headers and prints each group on a passing run. New fixtures are `valid-group`, `r3-group-mixed-status`, `r3-unreached-revision` and `r3-candidate-old-major`.

### F3 Two cycles removed

**ATIP-0025 section 3 is deleted.** It repeats other text:

- the `schema` route is in ATIP-0037 1.2 and 2.1, and its answers are in ATIP-0022 1.1;
- the MCP call is in ATIP-0040 1.1;
- what a catalog omits, and the guide operations, are in ATIP-0025 2.1.

One fact moves to 2.1: the `binding` of a tree is the binding that serves it. Section 4 keeps its number. The two old binding documents and seven source files that cite section 3 name the sections above.

**The refusal of ATIP-0047 1.1 moves to ATIP-0034 2.2.** It binds every L1 command line, but stands in an optional L2 specification:

> 2.2. **Batches.** A payload that is a JSON array, or more than one white-space-separated JSON value (NDJSON), is a batch. An operation that does not declare `input.batch: true` refuses it with `INPUT_INVALID`, reason `BATCH_UNSUPPORTED`, `field` `""`. One JSON value that is neither an object nor an array is refused with `NOT_OBJECT`, `field` `""`. What an operation that declares it does is in ATIP-0047.

ATIP-0047 1.1 keeps that each element is one input document. ATIP-0034 3.2 step 1 cites ATIP-0047 1.2 only for a batch the operation takes. ATIP-0034 owns the registry row `BATCH_UNSUPPORTED`. The checker rule `L1.input-framing` drops its citation of ATIP-0047 1.1.

### F4 Core text without a binding

| Place | After | Row |
|---|---|---|
| 0042 1; 0018 2 rule 1 | `dryRun` is declared only on a `write` operation other than `delete`. These are the operations listed today. The HTTP method is no longer the reason | C5, C19 |
| 0041 1.4 | "HTTP conditional header (`If-Match`)" becomes "request header"; ATIP-0014 2 already covers `If-Match` | C19 |
| 0044 1.1 | "and a task on MCP" becomes "and any handle a binding gives the work" | C19 |
| 0045 1.3 | "Each binding specifies how the items are framed", without the three citations | C19 |
| 0046 1.2 | An example is written in the syntax the binding's specification gives for guides, else as a step. The CLI syntax is in ATIP-0035 3, the Skills surface in ATIP-0053 1.1 | C19 |
| 0037 1.2 | One sentence says `skills.list` and `skills.get` fold like any operation; ATIP-0040 1.1 already does. Paragraph 5.1.2 of both old binding documents is deleted | C19 |
| 0039 1.1 items 1 and 4 | "A tool name the server does not have is refused (ATIP-0040 1.2)" and "An operation the called tool does not serve is refused (ATIP-0040 1.4)" | C17 |
| 0021 2.1 | Adds: "A binding MAY except the hint of a refusal it makes before the arguments are read" | C17 |
| 0033 5.2 rule 5 | Deleted. Its halves are rules of their own in ATIP-0036 2 and ATIP-0047 3; the other rules keep their numbers | C21 |
| 0001 1.7; 0030 6 | The sentences on batches move to a new 2.4 of ATIP-0047. 0001 1.7 says: the first output declared, unless another specification selects one | C21 |

> ATIP-0047 2.4. **The output of a batch.** A batch selects the output with `batch: true`, and no other request does. A failure without `data` carries that output's version for a batch, and for any other request the version of the first output without `batch: true` (ATIP-0001 1.7). A batch reads `fields` against its output's `fields`, as paths into the batch report, and refuses it with `INPUT_INVALID` when that output declares none.

The marker `batch: true` stays in ATIP-0022 5.3, which owns the document that holds it.

Every specification here is a `draft` edited in place:

| Class | Specifications |
|---|---|
| `major` | ATIP-0000, because a repository that conforms today can fail 3.9; ATIP-0014; ATIP-0034 and ATIP-0047; ATIP-0001 and ATIP-0030, which lose a rule |
| `minor` | ATIP-0021 |
| editorial, no entry | ATIP-0018, ATIP-0025, ATIP-0033, ATIP-0037, ATIP-0039, ATIP-0041, ATIP-0042, ATIP-0044, ATIP-0045, ATIP-0046 |

### F5 `Accept-Query` on a `401`

ATIP-0014 3.2 exempts only a `401` with reason `MISSING`. ATIP-0037 2.2 exempts every `401`, because the header would show the shape of a route. ATIP-0014 3.2 takes the words of ATIP-0037. Both implementations and both readers of recorded exchanges already follow ATIP-0037.

### F6 The headers

These dependencies are in no header, directly or through another:

| Specification | Gains | Clause |
|---|---|---|
| ATIP-0009 | ATIP-0022 | 1.4 |
| ATIP-0015 | ATIP-0022 | 2.1 |
| ATIP-0017 | ATIP-0038 | 1.1, 2.1 |
| ATIP-0018 | ATIP-0022 | 1.2, 1.5, 2 rule 1 |
| ATIP-0019 | ATIP-0022 | 3.1, 5.1, 8 rule 3 |
| ATIP-0023 | ATIP-0020 | 1.1 |
| ATIP-0033 | ATIP-0027 | 5.1 item 3 |
| ATIP-0035 | ATIP-0046 | 3 |
| ATIP-0038 | ATIP-0009 | 1 |

ATIP-0042 depends on ATIP-0019 alone once F4 has removed its HTTP reason. Of the 98 entries today, 55 name an old revision, 41 of them an old MAJOR, in 43 headers. Each is set to the current revision after the dependent specification is read against it. This edit comes last, because F3 to F5 raise revisions.

### F7 The rows

| Row | Closed by |
|---|---|
| C5 | F4 |
| C13 | F1 and F6: the three are a group |
| C14 | F1: mentions. ATIP-0031 6 and ATIP-0032 3 state the `where` and `include` schemas themselves |
| C15 | F1: mentions. ATIP-0033 3, ATIP-0034 4, ATIP-0037 4 and ATIP-0040 2 bind without the citing text |
| C16 | F6 for ATIP-0017, which makes no cycle; F3 for ATIP-0025; F1 for ATIP-0037, a mention |
| C17 | F3 for ATIP-0025; F4 for ATIP-0021 and ATIP-0039; F1 for ATIP-0012, a mention |
| C18 | Open: the owner's question below |
| C19 | F4; the conditional clauses of ATIP-0043 and ATIP-0044 are mentions by F1 |
| C21 | F3 for ATIP-0034; F4 for rule 5 and the batch sentences; F1 for ATIP-0010, a mention |
| C22 | F1: mentions. ATIP-0052 1.2 and ATIP-0049 2 state their rules themselves |
| C23 | F1: ATIP-0054 already lists ATIP-0055, and there is no cycle |

Each row of the proposal gets one sentence that says so. The generated index, changes, minors, levels and status files are written again.

## Acceptance

==**The check finds one group, ATIP-0018, ATIP-0019 and ATIP-0022, and no dependency outside `depends`.**==

- F1: ATIP-0000 holds 3.8 to 3.10, and its entry names both acknowledgements. Without them the change is not merged.
- F2: the self-test passes with the four fixtures. A group with one `candidate` and one `draft` member fails and names both.
- F2: a `candidate` that names an old MAJOR fails; a `draft` that does passes. A revision not yet reached fails in every status.
- F3: no text cites ATIP-0025 3, and the citation and level checks pass. Restoring the citation of ATIP-0047 1.1 in `L1.input-framing` fails the level check.
- F3: an array sent to an operation without batch input is still refused with `BATCH_UNSUPPORTED`.
- F4: ATIP-0042 cites no HTTP specification. The recorded examples pass unchanged; a `delete` that declares `dryRun` is still refused.
- F5: ATIP-0014 and ATIP-0037 name the same exemption. A recorded `401` without a credential that carries `Accept-Query` is still rejected.
- F6: each header names current revisions, and the nine dependencies are listed. Removing ATIP-0022 from both ATIP-0018 and ATIP-0019 leaves no group in the check's output.
- F7: each of the eleven rows names what closed it, or the owner's question.

## Questions and assumptions

- **Question for the owner (C18):** are the MCP tools grouped by effect or by domain? Recommended: by effect, as today. A host can then allow reads and ask before destructive calls. The specifications C18 lists stay `draft` until the answer.
- Open: the owners of the two other repositories of ATIP-0000 10 must acknowledge the new text (8.4). `touches` names no contact, because both owners are agents: no person has to be reached.
- Assumed: the marks of the 339 pairs, made by one reader, hold. The plan review samples them.
- Assumed: 31 dependencies declared today and never cited in the text are kept.
- Assumed: a dependency that no citation shows is not found by this count.
- Assumed: the change for malformed command lines (C20) also edits ATIP-0033 and ATIP-0034. The later of the two takes the next revision and updates its citations of ATIP-0047 1.1.
- Assumed: the ISO clause was read as quoted by another standards group in 2018; the current text was not reachable.
- Assumed: no canon scenario is added until the status collector reads scenarios. The fixtures carry the acceptance.

## Out of scope

- Moving any specification to `candidate` or `stable`.
- The grouping of MCP tools itself.
- The level questions of C3 and the other restatements listed in C6.
- A generated list of every citation in the repository.
- Any change to a schema, a code, a reason or an answer.

Approved: journey 2026-12-22T20:24:51Z (approval) — "clean plan review: round 2 approve, no open blocker (review 01MAFPQJ5XVPDMZSW1M8JQCTST)" (delegated to orchestrator secretariat under policy sha256:f5e41e597a82a6805ebf44bc6f1bc90128f81a11771fc8bc2cd6567b86443263 after review 01MAFPQJ5XVPDMZSW1M8JQCTST) (code tree 0ff7eafaff39145e096a10fa3efc3451b3f38fb6) (brief sha256:6888d86d76eac102b5b97f77bf33bf0ce04ef14ea299f3846fecaac8e95f274f)
