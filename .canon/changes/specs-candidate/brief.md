---
touches: []
waive:
  - rule: prose.code-citation
    section: flow
    reason: "section numbers, member names and check names are what this change settles"
  - rule: prose.code-citation
    section: detail
    reason: "section numbers, member names and check names are what this change settles"
  - rule: prose.code-citation
    section: acceptance
    reason: "section numbers, member names and check names are what this change settles"
  - rule: prose.length
    section: detail
    reason: "holds the row-by-row closure of the nine uncovered obligations and the proposed text"
  - rule: prose.length
    section: brief
    reason: "the excess is the tables of Step detail"
---
# The atip/2 specifications become candidate

Source: spec/ATIP-0000.md#4-status, spec/ATIP-0000.md#7-acceptance, spec/ATIP-0004-versions.md#5-the-minors-of-atip2; decisions/D60-minor-is-a-list-of-revisions.md, decisions/D61-release-as-draft.md; issues monotide-haus/atip#212 and monotide-haus/atip#243.

## Intent

All 56 specifications are `draft`, so no conformance claim may cite one. D61 ruled that the minor `2.0` closes when they are `candidate`. The gate asks for a named check for every MUST, and nobody had counted. A reading of the 55 specifications of `atip/2` found 168 obligations:

| Verdict | Count |
|---|---|
| A checker rule judges it whole | 80 |
| A checker rule judges a part of it | 46 |
| A test of a library pins it | 17 |
| Only the judge of the examples sees it | 1 |
| Nothing checks it | 8 |
| No program can check it | 16 |

## Desired outcome

- ==**All 56 specifications are `candidate`, and the minor `2.0` is a closed list.**==
- One file in the repository names, for every MUST, the check that judges it, what that check does not reach, or why no program can judge it.
- The repository check fails when a MUST has no row there.
- The nine obligations without a checker rule or a test have one, or a stated reason.
- A server that conforms today still conforms, except one that breaks an obligation nobody checked.

## User flow

1. F1 An editor adds or rewords a MUST → runs the specification check → sees ==**the sentence that has no row**== → names its check.
2. F2 A tool author runs the checker → sees the obligations nobody judged before → fixes what fails.
3. F3 A stream client loses its connection → sends the last event id as `cursor` → receives what follows it, or `CURSOR_INVALID` before any stream opens.
4. F4 A caller repeats a batch whose items carry keys → sees the first answers → no effect runs twice.
5. F5 A reader opens a specification → sees `candidate`, its conformance artefact and its implementations → cites it in a claim.
6. F6 A tool author declares `2.0` → finds its fixed list in ATIP-0004 section 5 → knows which revisions bind the tool.

## Step detail

### F1 The coverage file

==**`spec/coverage.json` has one row per obligation.**== A row holds the specification, the section, the sentence, the checks and the tests. Its `gap` says what the check does not reach, and its `reason` says why no program can judge it. The file is written by hand, because which check judges a sentence is a judgement.

`scripts/specs.ts` gains the check X7. It refuses, for every specification of `atip/2` that is not `withdrawn`, a `draft` included:

- a sentence with MUST or MUST NOT that no row quotes;
- a row whose sentence is not in the specification;
- a check that the checker does not register, or a test file that does not exist;
- a row with no check, no test and no `reason`.

A passing run prints how many MUSTs a check judges whole, how many in part, and how many carry only a `reason`. An editor who writes a reason to avoid a check raises a number everyone sees.

ATIP-0000 4.1 asks for "a check for every MUST", which 16 obligations cannot meet. Most bind a caller, whose code no checker runs. The gate becomes:

> The conformance artefact exists and, for every MUST, names a check or says why no program can judge it; the registry rows are claimed; one implementation passes

Section 7 item 1 takes the same exception. A row with a `gap` passes the gate of `candidate`. For `stable`, section 7 still asks that the check covers the MUST, so each `gap` is the work that is left.

### F2 The nine obligations

| Obligation | Closed by |
|---|---|
| 0002 3.3: a check that examined nothing does not answer `ok: true` | New rule `L0.unverifiable`. The fixture lists a request with an empty scope; without one the rule does not apply |
| 0006 1.1: no followable step carries a secret | New rule `L0.step-secrets`. The crate's redaction runs over the arguments of every `hint` and `meta.next`; a value it would replace fails |
| 0007 2.1: query results and relations are scoped to the caller | A `reason`: which records another caller may see is the tool's own policy |
| 0014 2: no `Link` with `rel="next"` on a `QUERY` list | `L1.http-method` reads the header of a paged `QUERY` answer |
| 0022 1.4: a code in both registries has one meaning | `L1.catalog` compares the two registries |
| 0023 1.1: every relation is declared | `L1.constraints`: a refusal with reason `CONSTRAINT` from an operation that declares no constraint fails. The rest is a `gap` |
| 0035 1.3: no pointer to `schema` without `schema` | New rule `L0.help-schema`: help that names `schema` is followed once |
| 0050 1.1: an unknown resume position is refused | F3 |
| 0055 2.2: work ids are unique across monitors | `L2.mcp-tasks`: one id under two monitors in a run fails |

Three sentences change because they contradict their own specification:

| Place | After |
|---|---|
| 0005 1.1 | "MUST NOT fail a document because a member other than `meta.contract` ..."; the table already refuses an unknown contract |
| 0022 5.2 | An operation does not list an implied core code. A finer code that replaces `INPUT_INVALID` MAY be listed, as both implementations accept |
| 0043 1 step 5 | "a caller MUST NOT start the same work under a new key meanwhile". A tool cannot tell that two keys mean the same work |

ATIP-0014 section 2 gains the text of issue 243. The `Location` of a `201` identifies the item. When its `get` requires an argument beyond `id` and `parent`, the item is read there with `QUERY` and the values of `meta.context`.

### F3 Resuming a stream

ATIP-0050 1.1 tells the server to resume after the `Last-Event-ID` header. It does not say how the operation learns the position, and neither library reads the header. The one consumer that resumes sends the position as the `cursor` argument and forbids the header.

| Design | Gives | Costs |
|---|---|---|
| Read the header as the `cursor` | A browser that reconnects goes on where it was | The browser repeats its first URL, so two positions arrive and one must win. No consumer asks for it |
| A new handler input for the header | Direct | The command line and MCP have no such header, so one operation resumes in two ways |
| **`cursor` only, recommended** | One position and one refusal on every binding, and nothing to build in a library | A browser's own reconnect does not resume |

The WHATWG HTML standard, section 9.2, sends the header only on the browser's own reconnect. The paragraph leaves ATIP-0050, and ATIP-0045 section 1 gains:

> 1.4. **Resuming.** An operation with a `stream` output resumes when it declares `cursor`. The `id` of each of its events is then a cursor (ATIP-0028 1.2). A caller that lost the stream sends the last `id` it received as `cursor`, and the stream goes on with the event after it.

An unknown or expired position is refused as any cursor is, before the stream begins. The new rule `L2.stream-resume` runs on every binding over each stream operation that declares `cursor`. It sends an unknown position, and it resumes after an event it received. A later minor can still add the header.

### F4 A keyed item of a batch

`handleBatch` never reserves the key of an item, so a repeated batch runs again. ATIP-0047 section 2 gains:

> 2.5. **Keys.** An element that gives `idempotencyKey` is handled as the single request with that key would be (ATIP-0043 1). A replayed element reports the `status` and `data` of its first run. A key that conflicts fails its element.

The package reserves, settles and replays per element with the code a single call uses. The checker's replay rule sends a keyed batch twice where the fixture lists one.

### F5 The status

Every specification gets a revision entry with `status: candidate`. Its header names `spec/coverage.json` as `conformance`, and `packages/atip` and `crates/atip` as `implemented-in`, each where it implements the specification. ATIP-0000 names `scripts/specs.ts` for both. The 155 registry rows move from `alpha` to `beta`, because rule R5 forbids a specification more stable than its rows.

The implementation that passes is the TypeScript example tool, which CI checks at L2 on the command line, HTTP and MCP.

### F6 The minor

ATIP-0004 5.3 becomes the closed list of `2.0`: 55 specifications, each at the revision this change gives it. After that, a new MUST that a conforming tool can fail needs `atip/3`, and an addition needs `2.1`. `meta.contractVersion` stays `"2.0"`.

**The units of work.**

| Unit | Files |
|---|---|
| Coverage | `spec/coverage.json`, `scripts/specs.ts`, its fixtures |
| Checker | `crates/atip-check`, `crates/atip/src/check`, the fake tool with one seed per new rule |
| Package | `packages/atip`: the keyed batch, and a test that resumes a stream |
| Text | the sentences of F2 to F4, their revisions and the changelog |
| Last pull request | every status, the registry rows, the closed list, ATIP-0000 |

Two pull requests carry them, and the libraries are released before the checker.

The first holds F1 to F4: the coverage file, the rules, the keyed batch and the text they need. The last holds F5, F6 and the new gate of ATIP-0000. Before it, the owners of the repositories that use `atip/2` are asked once what still has to break, because a closed minor takes no new MUST. What they name goes in first.

## Acceptance

==**The specification check passes with 56 `candidate` headers and no open minor.**==

- F1: removing a row, misquoting a sentence, naming an unknown rule and leaving a row empty each fail X7 in a fixture of their own.
- F1: a passing run prints the three counts, and a fixture pins them.
- F2: each new or widened rule fails on a seeded fault of the fake tool and passes without it.
- F2: the TypeScript example tool passes at L2 on the three bindings, its catalog unchanged.
- F3: a request with the id of the second event as `cursor` receives the third event first. An unknown id is refused with `CURSOR_INVALID` and no stream on each binding. A fake tool that streams after an unknown id fails `L2.stream-resume`.
- F4: a keyed batch sent twice runs each handler once and gives equal reports. The same key with another payload fails that element with `IDEMPOTENCY_KEY_CONFLICT`.
- F5: a `draft` member left in the group of ATIP-0018, ATIP-0019 and ATIP-0022 fails. An `alpha` row left in a registry fails.
- F6: a changed row of the closed list fails the check against the base.

## Questions and assumptions

- Open: of the owners of the two other repositories of ATIP-0000 10 (8.4), one acknowledged the new gate and the other was asked. Without both the last pull request is not merged.
- Assumed: the verdicts of the 168 rows, made by two readers of the code, hold. The review of the pull request samples them.
- Open: what the owners of the repositories that use `atip/2` still want to break before the minor closes. With nothing to add, it closes.
- Assumed: the annexes are not counted. They bind only where a specification refers to them.
- Assumed: no server reads `Last-Event-ID` for an atip/2 stream today. The two libraries and the one consumer read for this do not.
- Assumed: a tool that fails a new rule broke the text before; the rule is no new obligation.

## Out of scope

- Closing the 46 partial checks, which `stable` needs.
- Moving any specification to `stable`.
- Naming rules for operations (issue 240), which a later minor can add as a SHOULD.
- Issues 207 and 208, which are faults of the package.
