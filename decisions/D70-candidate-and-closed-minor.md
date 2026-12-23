# D70. The specifications are `candidate`, and the minor `2.0` is closed

Date: 2026-12-23 · Version: 2.0 · Where: `spec/`, `spec/coverage.json`, `spec/ATIP-0004-versions.md` section 5

[D61](D61-release-as-draft.md) ruled that the minor `2.0` closes when its specifications are `candidate`. This record says
what they had to show, and what closing means for a tool. ATIP-0000 8.1 leaves the move to the owner of the specifications.

What it settles:

- **The gate of `candidate`.** For every MUST, the conformance artefact names a check, or says why no program can judge it
  (ATIP-0000 4.1). The old wording asked for a check for every MUST. Some bind what a caller does with an answer, or the
  meaning of a value, and no checker sees either.
- **The conformance artefact** of the 56 specifications is `spec/coverage.json`. The specification check refuses a MUST
  without a row, and prints how many are judged whole, in part, or carry only a reason.
- **A partly judged MUST passes the gate of `candidate`.** Its row says what the check does not reach. For `stable`, that
  part has to be judged too (ATIP-0000 7).
- **The list of `2.0`** is in ATIP-0004 5.3. Every specification entered it with the revision that made it `candidate`.
- **After the close,** a new MUST that a conforming tool can fail, a rename and a changed meaning need `atip/3`. An
  optional member, a new value, a SHOULD, a MAY and a MUST that binds only documents declaring `2.1` can enter `2.1`. A
  sentence that is only made clearer changes no list.
- **A wrong sentence can still be corrected.** Two sentences of `2.0` may turn out to contradict each other, or one may ask
  what no tool can do. ATIP-0004 2.1 lets the next minor correct it, as long as every tool that passes the checks of `2.0`
  passes them still.
- **The text of `2.0`** is the text at the tag `v2.0`. A `candidate` is edited in place, so the files on the main branch move on.

Set aside:

- **Closing with sentences nobody had checked.** The count found nine MUSTs that no rule and no test touched. They were
  closed first, because a rule that tools turn out to break could not have been corrected afterwards.
- **Leaving `Last-Event-ID` in `2.0`.** No server read it. A later minor can add it as an option.
