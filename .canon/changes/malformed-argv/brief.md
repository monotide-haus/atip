---
touches: []
waive:
  - rule: prose.code-citation
    section: brief
    reason: "option names, reasons, pointers and rule ids are the contract terms this change settles"
  - rule: prose.code-citation
    section: intent
    reason: "option names and reasons are contract terms"
  - rule: prose.code-citation
    section: outcome
    reason: "option names and reasons are contract terms"
  - rule: prose.code-citation
    section: flow
    reason: "option names and reasons are contract terms"
  - rule: prose.code-citation
    section: detail
    reason: "the specification text, the measured command lines and the files that change are what these steps settle"
  - rule: prose.code-citation
    section: acceptance
    reason: "the command lines are the inputs a reader needs to run the check"
  - rule: prose.code-citation
    section: questions
    reason: "option names and reasons are contract terms"
  - rule: prose.length
    section: detail
    reason: "holds the measurement, the proposed specification text, the revision entries, the checker rules and the migration"
  - rule: prose.length
    section: brief
    reason: "the excess is the tables of Step detail"
---
# One refusal for each malformed command line

Source: contradiction C20 of proposals/spec-split.md section 8, and its lines 95-101 and 278.

## Intent

A caller that sends a malformed command line gets exit 2 and `INPUT_INVALID` from most ATIP tools. The reason and the pointer depend on the tool. An option without its value is `INVALID_VALUE` in one implementation and `SYNTAX` in the other.

No numbered specification says which argv is malformed. ATIP-0033 2.1 gives only the grammar a tool accepts, and ATIP-0034 3.2 refuses "malformed argv" without defining it. The one text that names cases is Table T10 of the old CLI binding, which allows two reasons. ATIP-0010, ATIP-0011, ATIP-0033 and ATIP-0034 cannot leave `draft` until this is settled.

## Desired outcome

- ==**Each malformed command line has one code, one reason, one `field` and one exit status, stated in ATIP-0033.**==
- When a command line has several faults, every tool reports the same one.
- The grammar of ATIP-0033 2.1 does not change.
- Tables T7 and T10 stand in ATIP-0011 as informative examples. The old CLI binding document holds no rule.
- The checker has a rule for each new MUST.
- The Rust and TypeScript implementations give the same answers.

## User flow

1. F1 A caller sends a command line with one fault → sees `INPUT_INVALID` with the reason and `field` of that case, exit 2 → corrects the command line.
2. F2 A caller sends a command line with several faults → sees the fault that comes first in a fixed order → corrects it and sends again.
3. F3 A reader looks up a framing failure in ATIP-0011 → sees an example with the section that states its rule → follows it to ATIP-0033 2.4.
4. F4 A tool author runs the checker → sees the rule and the command line that got another answer → corrects the tool.
5. F5 A tool author takes the new release → reads the changelog → changes callers that branch on a replaced answer.

## Step detail

### F1 One fault

**Today.** The Rust column is the released `atip` 0.10.3 command, whose crates equal this base. The TypeScript column is `@monotide/atip` 0.6.0 running the repository's `acme` test tool. Each answer is `INPUT_INVALID`, exit 2, with `--json`, unless the cell says otherwise.

| Case | Rust: argv and answer | TypeScript: argv and answer |
|---|---|---|
| Option without its value | `check --level`: `INVALID_VALUE`, `/level` | `members list --team`: `SYNTAX`, `""` |
| `--input` without its value | `schema --input`: `INVALID_VALUE`, `/input` | `members list --input`: `SYNTAX`, `""` |
| Undeclared long option | `check --bogus-xyz`: `UNKNOWN_ARGUMENT`, `/bogusXyz`, no `expected` | `members list -t core --bogus-xyz`: `UNKNOWN_ARGUMENT`, `/bogusXyz`, `expected` given |
| The same, a word after it | `check --leve L0`: `UNKNOWN_ARGUMENT`, `/leve` | `members list -t core --tea x`: `SYNTAX`, `""` |
| Undeclared short option | `check -x`: `UNKNOWN_ARGUMENT`, `/x` | `members list -t core -x`: `SYNTAX`, `""` |
| An operand's argument as an option | `skills get --id x`: `UNKNOWN_ARGUMENT`, `/id` | `members get --id 7`: `SYNTAX`, `""` |
| Operand beyond the positions | `skills get a b`: `SYNTAX`, `""` | `members get 7 8`: `SYNTAX`, `""` |
| Second word for `schema` | `schema skills get`: `SYNTAX`, `""` | `schema members get`: accepted, exit 0 |
| Value on a boolean | `check --deep=true`: `SYNTAX`, `""` | `members list -t core --all=true`: `SYNTAX`, `""` |
| Value on `--json`, beside a plain `--json` | `check --json=true`: `SYNTAX`, `""` | `members list -t core --json=true`: `UNKNOWN_ARGUMENT`, `/json` |
| Single-valued option twice | `check --level L0 --level L1`: `CONSTRAINT`, `/level` | `members list -t core --team ops`: `SYNTAX`, `""` |
| Boolean twice | `check --deep --deep`: `CONSTRAINT`, `/deep` | `members list -t core --all --all`: accepted, exit 0 |
| Option after `--`, a position free | `skills get -- --full`: read as the id, `SKILL_NOT_FOUND` | `members get -- --full`: read as the id, `MEMBER_NOT_FOUND` |
| Option after `--`, no position free | `check -- --level L0`: `UNKNOWN_ARGUMENT`, `/level` | `members list -t core -- --team ops`: `SYNTAX`, `""` |
| Empty option name | `check --=x`: `UNKNOWN_ARGUMENT`, `/` | `members list -t core --=x`: `SYNTAX`, `""` |
| Another element that is no option name | `check --Bin a`: `UNKNOWN_ARGUMENT`, `/Bin` | `members list -t core --Team x`: `SYNTAX`, `""` |
| Short options bundled | `check -xyz`: `UNKNOWN_ARGUMENT`, `/x` | `members list -t core -xyz`: `SYNTAX`, `""` |
| Short option joined with `=` | `check -h=1`: prints help, exit 0 | `members list -t=core`: `SYNTAX`, `""` |

The Rust crate itself maps no parse failure. The `atip` command and the checker's test tool each map clap's errors, so every other clap tool answers by a mapping of its own.

What the reference checker judges today:

| Case | Rule | What it accepts |
|---|---|---|
| Undeclared long option | `L1.unknown-argument` | any refusal whose code has the condition `INVALID`; reason, `field` and `expected` are not read |
| `--input` twice | `L1.input-framing` | `INPUT_INVALID` at `""`; the reason only when given |
| Operand beyond the positions | `cli.unexpected-operands`, on recorded exchanges | nothing: it rejects the recording even when the answer is the right refusal |
| `SYNTAX` with a `field` | `error.field-frame`, on recorded exchanges | `""`, except for control arguments and `idempotencyKey` |
| Every other case | none | any answer |

**After.** ATIP-0033 takes this text:

> 2.4. **Malformed argv.** A tool MUST refuse each case of this table with exit 2 and `INPUT_INVALID`, or the finer code it registers in its place (ATIP-0002 4.2). An `INPUT_INVALID` refusal MUST carry the reason and the `field` of its case. "Before `--`" means after the command words and before the first `--` that is an element of its own.
>
> | Case | `reason` | `field` |
> |---|---|---|
> | **Value missing.** An option that takes a value ends argv, or the next element starts with `-` and is not `-` alone | `SYNTAX` | `""` |
> | **Value on a switch.** A value is joined to a `boolean` or `cli.count` option, or to `--json`, `--help` or `--version`; an empty value counts | `SYNTAX` | `""` |
> | **Option repeated.** An option that takes one value is given again, with the same value or another | `SYNTAX` | `""` |
> | **Not an option.** An element before `--` starts with `-` and is none of `-`, `--name`, `--name=value` and `-` with one letter, `name` as in 2.1 | `SYNTAX` | `""` |
> | **Option undeclared.** A long or short option that is neither an option of the operation nor a transport flag of section 4; the name of an operand is no option | `UNKNOWN_ARGUMENT` | `"/<name>"`: the camelCase name, or the letter of a short option |
> | **Operand beyond the positions.** An operand, before or after `--`, for which no `cli.position` is left | `SYNTAX` | `""` |
>
> These cases hold for `--input` as for any option that takes one value. A `boolean` option or `--json` given again means what it means once. An empty element is a word: a value or an operand.

`expected` of an undeclared option lists every declared argument, as ATIP-0002 1.1 already requires. The message may name a declared option, never a value (ATIP-0006 1.1).

| Compared | Value missing | Undeclared | Operand too many | Value on a switch | Valued option twice | After `--` |
|---|---|---|---|---|---|---|
| POSIX Utility Conventions (Issue 8) and `getopt` | error | error | by utility | none defined | read in order | operand |
| Python 3.14 `argparse` | refused, 2 | refused, 2 | refused, 2 | refused, 2 | last wins | operand |
| commander 15.1 | refused, 1 | refused, 1 | refused, 1 | refused, 1 | last wins | operand |
| Node 26 `parseArgs` | error | error | accepted | error | last wins | operand |
| clap 4.6, through `atip` | refused, 2 | refused, 2 | refused, 2 | refused, 2 | refused, 2 | operand |
| ATIP after | refused, 2 | refused, 2 | refused, 2 | refused, 2 | refused, 2 | operand |

ATIP differs from these conventions in three places:

- A repeated valued option is refused, because ATIP-0024 2.1 forbids ignoring an argument. Both implementations already refuse it.
- A value that starts with `-` must be joined. POSIX and commander take the next element whatever it is; `argparse` and `parseArgs` refuse it as ATIP does.
- Bundled and joined short options are refused, as ATIP-0033 2.2 already says. POSIX guideline 5 and all four parsers accept them.

For a repeated option without a value, POSIX 12.1 leaves the result undefined unless stated. The three parsers run directly accept it, and so does ATIP.

### F2 Several faults

| Faults together | Rust today | TypeScript today | After |
|---|---|---|---|
| No operation named, undeclared option | `UNKNOWN_ARGUMENT` | `OPERATION_REQUIRED` | `OPERATION_REQUIRED` |
| Undeclared option, required argument missing | `UNKNOWN_ARGUMENT` | `MISSING_ARGUMENT`, both in `details` | `UNKNOWN_ARGUMENT` |
| Undeclared option, then a word the id refuses | not run | `INVALID_VALUE`, `/id` | `UNKNOWN_ARGUMENT` |
| Undeclared option, then a value missing | `UNKNOWN_ARGUMENT` | `SYNTAX` | `UNKNOWN_ARGUMENT` |
| Broken inline `--input`, a value missing | `INVALID_VALUE` of the option | `SYNTAX` | `SYNTAX` |
| Unreadable `--input` file, undeclared option | not run | `UNREADABLE` | `UNKNOWN_ARGUMENT` |

ATIP-0033 takes this text:

> 2.5. **Order.** The command words are resolved first (1.1), after any tool-wide option the tool accepts before them. A request that names no operation is answered with `OPERATION_REQUIRED` or `OPERATION_NOT_FOUND`, whatever else argv holds. With `--json`, `--help` and `--version` are answered next (ATIP-0035 1.2). The elements before `--` are then read in order, and the first one at fault is the answer. Operands are counted last. Only an argv without a fault is read further: the source of `--input`, then the values (2.3).

An undeclared option comes before every check of values, because nobody knows whether it takes the next word. Today `members get --bogus "a b"` blames `/id` for a word that belongs to the option.

ATIP-0034 3.2 says today that `--input` is read before argv is parsed. Both implementations do the opposite for the faults of argv's form, since `--input` is found by reading argv.

### F3 The specifications

Every specification here is a `draft` and is edited in place. The rule enters ATIP-0033 before the tables enter ATIP-0011, in one pull request.

| Specification | Change | Revision entry |
|---|---|---|
| ATIP-0033 | 2.4 and 2.5 are added. Rule 5 of 5.1 is removed: 2.5 gives its result for every option | 3.0, `major`: "which argv is malformed, the reason and `field` of each case, and the order in which faults are reported; rule 5 of 5.1 is dropped, since a request that names no operation is answered so whatever options follow" |
| ATIP-0034 | 3.2 step 1 begins with "Refuse malformed argv (ATIP-0033 2.4)" and then reads `--input`. Step 2 loses its last sentence. 1.2 cites ATIP-0033 2.4 for `--input` twice or without a value. Step numbers stay | 2.0, `major`: "malformed argv is refused before `--input` is read" |
| ATIP-0024 | 1.1 step 1 item 4 names "the form of argv and options the operation does not declare (`UNKNOWN_ARGUMENT`)". In step 2, unknown argument keys are keys of the input document | 2.0, `major`: "on a binding with options, an undeclared option is refused while the request is framed, before the input document is validated" |
| ATIP-0002 | The 4.1 row of `INPUT_CONFLICT` reads "Argv and `--input` give one argument different values". Its registry row changes with it | 4.0, `major`: "`INPUT_CONFLICT` is between argv and `--input`; an option given twice on argv is malformed (ATIP-0033 2.4)" |
| ATIP-0011 | Section 2, "Examples (informative)", takes Tables T7 and T10 | none: examples are editorial (ATIP-0000 6.2) |
| ATIP-0010 | 2.5 loses its citation of Table T10; the sentence already states the rule | none: editorial |

The four entries are `major` because an implementation that conforms today can fail each. No code, reason or registry row is added.

**Table T7 in ATIP-0011** keeps its cases, begins "At L2", and names the section that states each. It gains the precision of ATIP-0044 1.2: `failed` answers `<SUBJECT>_FAILED`, and `cancelled` answers `<SUBJECT>_INCOMPLETE` or `<SUBJECT>_FAILED`.

**Table T10 in ATIP-0011:**

| Situation | Exit and answer | Stated in |
|---|---|---|
| At L1: malformed argv | 2, `INPUT_INVALID`, `SYNTAX` or `UNKNOWN_ARGUMENT` by case | ATIP-0033 2.4 |
| At L1: `--input` over `input.maxBytes`, or a query over `query.limits`; at L2: a batch over `input.maxItems` | 2, `INPUT_TOO_LARGE`, `TOO_MANY_BYTES`, `TOO_COMPLEX` or `TOO_MANY_ITEMS` | ATIP-0034 1.4, ATIP-0031 4, ATIP-0047 2.1 |
| At L1: `--input` unreadable, a terminal, empty, no JSON, no object, a batch not taken, or holding a control argument | 2, `INPUT_INVALID` with the reason of the case | ATIP-0034 1.2, 1.3 and 3.1, ATIP-0002 4.3, ATIP-0047 1.1 |
| At L1: a value, a constraint or a validator fails | 2, `INPUT_INVALID` or the declared code, with a pointer | ATIP-0034 3.2 step 5 |
| The runtime cannot start | not 0, stdout empty | ATIP-0010 2.5 |

**What remains of `spec/binding-cli.md`:** the mapping summary of section 1, the pointers, and the informative list of 10.2. Sections 6.2 and 6.4 become pointers to ATIP-0011 2. Its status line no longer says that two tables stand there.

These follow in the same pull request:

- `proposals/spec-split.md`: lines 95-101, the ATIP-0010 row of 6.2, C11 and C20 say how it was settled;
- the comment on the two tables in `scripts/specs.ts`;
- the checker's citations: `cli 6.4` becomes ATIP-0033 2.4 or ATIP-0034 1, and `cli 6.2` is dropped beside ATIP-0044 1;
- the generated `CHANGES.md`, `LEVELS.md`, `status.json` and `STATUS.md`.

### F4 The checker

| MUST | Rule | What it sends and expects |
|---|---|---|
| Option undeclared | `L1.unknown-argument`, stricter | the probe with `--bogus-xyz`, with `--bogus-xyz=1`, with a word after it, and with an unused short letter: reason, `field`, and `expected` equal to the declared arguments |
| The five `SYNTAX` cases | `L1.malformed-argv`, new, deep | one `read` operation with each case, `--json=true` and `--=x` included; operands too many before and after `--`: `SYNTAX`, `""`, exit 2 |
| Order | `L1.argv-order`, new, deep | an undeclared option with no operation, with a required argument missing, with an extra operand, and with an `--input` file that does not exist |
| A switch given again | `L1.argv-grammar`, extended | the same answer with `--json` once and twice, and with a declared boolean once and twice |
| `--input` without a value | `L1.input-framing`, extended | `SYNTAX` at `""`; the reason is required |

A case the tool's catalog cannot express is reported as unsupported. A finer code of ATIP-0002 4.2 is accepted in place of `INPUT_INVALID`, and its reason is then not judged. Each rule gets a seeded fault in the checker's test tool that makes it fail.

For recorded exchanges, `cli.malformed-argv` replaces `cli.unexpected-operands` in both readers, the crate's and `scripts/check.ts`. A recording whose argv is malformed must hold the refusal of 2.4. Both readers today swallow the next option as a missing value, keep the last of two values, and drop a value on a switch.

`examples/cli/refusals.json` gains one refusal per case. Its recording of `members list --bogus` changes from `MISSING_ARGUMENT` to `UNKNOWN_ARGUMENT`. Each case also gets an invalid example.

### F5 The implementations and the migration

**Rust.** The `atip` crate gains one public function that reads argv against the catalog before clap does. It returns the refusal of 2.4 and 2.5, or nothing. The `atip` command and the test tool call it and delete their mappings of unknown, missing and repeated options. Clap's value, requirement and conflict errors keep their mapping. A repeated boolean must no longer reach clap's own refusal.

**TypeScript.** The command-line reader:

- judges the form of all of argv before it converts a value;
- refuses an undeclared option itself, long or short, and no longer puts it in the input document;
- counts operands last;
- treats a value on `--json`, `--help` or `--version` as a value on a switch;
- stops joining several words after `schema` into one id.

The exit status changes in three answers and the code in one. All others change reason or `field` only.

| Who | Today | After | What to do |
|---|---|---|---|
| Callers of Rust tools | `atip --bogus`: `INPUT_INVALID` | `OPERATION_REQUIRED`, exit 2 | name the operation |
| | a boolean twice: exit 2 | accepted | nothing |
| | `-h=1`: exit 0 | `SYNTAX`, exit 2 | give `-h` |
| | value missing: `INVALID_VALUE`; option repeated: `CONSTRAINT` | `SYNTAX`, `""` | read `SYNTAX` |
| | empty or invalid name, bundled letters, option after `--` with no position free: `UNKNOWN_ARGUMENT` | `SYNTAX`, `""` | read `SYNTAX` |
| Callers of clap tools with short options | `-tcore`, `-t=core`, `-ab` accepted by clap | `SYNTAX`, exit 2 | write `-t core`, `-a -b` |
| Callers of TypeScript tools | `schema members get`: exit 0 | `SYNTAX`, exit 2 | `schema members.get`, the one spelling of ATIP-0035 2 |
| | undeclared short option: `SYNTAX` | `UNKNOWN_ARGUMENT`, `/<letter>` | read `UNKNOWN_ARGUMENT` |
| | undeclared long option with another fault: that fault | `UNKNOWN_ARGUMENT` | read `UNKNOWN_ARGUMENT` |
| | `--json=true`, `--help=1`: `UNKNOWN_ARGUMENT` | `SYNTAX`, `""` | give the flag alone |

A caller that renders steps by ATIP-0034 4 sends none of these forms.

`atip`, `atip-check` and `@monotide/atip` are released together, each as its next minor version. The changelog holds this table. The package's smoke test, which calls `schema members get`, takes the dotted id. Its test that expects `SYNTAX` for an undeclared short option is updated. Rollback is a revert before the first release tag, and a new release after it.

## Acceptance

==**Every case of ATIP-0033 2.4 gets the same code, reason, `field` and exit status from the Rust command and the TypeScript package.**==

- F1: each command line of the first table, run again, gives the answer of 2.4. A boolean given twice succeeds. An operand after `--` that has a position is still read as that operand.
- F1: an undeclared option answers with `expected` equal to the operation's declared arguments. Without `expected` the checker fails the tool.
- F2: each row of the F2 table gives its last column in both implementations. With an `--input` file that does not exist and an undeclared option, the answer is not `UNREADABLE`.
- F3: the specification check passes with the four revision entries. Removing one entry while its revision changes fails it. No numbered specification cites `spec/binding-cli.md`.
- F3: the citation and level checks pass, and no checker rule cites `cli 6.2` or `cli 6.4`.
- F4: the checker passes both implementations. Each seeded fault fails the rule that names it.
- F4: a recorded success for a malformed argv is rejected with `cli.malformed-argv`, and a recorded right refusal passes.
- F5: the crate and package tests pass. A bundled short option, which clap alone accepts, is refused.
- F5: a step rendered in either form of ATIP-0034 4 is answered as before.

## Questions and assumptions

- Assumed: the sentence "MUST accept at least this grammar" of ATIP-0033 2.1 stays. 2.4 refuses only forms that 2.1 and 2.2 already leave out.
- Assumed: `field` of an undeclared short option is its letter, as the Rust command answers today, even when an argument has that one-letter name.
- Assumed: a valued option repeated with the same value is refused too, as both implementations do.
- Assumed: the two-word spelling of `schema` in the TypeScript package has no users who need a transition. Callers outside this repository were not measured.
- Assumed: clap accepts `-tcore`, `-t=core` and `-ab` for declared short options. That is its documented behaviour; only `-h=1` was run.
- Assumed: one function in the crate can read argv from the catalog alone, since the catalog lists every option the parser accepts.
- Assumed: this change adds no canon scenario until the repository's status collector reads scenarios. The checker rules and package tests carry the acceptance.
- Assumed: `touches` names no deletion. What goes is one rule of a draft specification and the old mappings of parser errors. No data and no feature in use is removed.

## Out of scope

- The grammar of ATIP-0033 2.1 and the values of 2.3.
- Which wins in text mode when `--help` stands beside a malformed element.
- An argument that is not UTF-8. The Rust command refuses it with `SYNTAX`; whether the TypeScript package can see it was not measured.
- Arguments on argv beside a batch: the TypeScript package refuses them with `SYNTAX`, and the Rust crate merges them into each item.
- Reasons the TypeScript package leaves out for `--input`: an empty value is answered without `EMPTY`.
- The other contradictions of proposals/spec-split.md section 8.

Approved: journey 2026-12-22T18:55:15Z (approval) — "clean plan review: round 1 approve, no open blocker (review 01MAF8WH2SS2BQY6V63ZB69DPM)" (delegated to orchestrator secretariat under policy sha256:f5e41e597a82a6805ebf44bc6f1bc90128f81a11771fc8bc2cd6567b86443263 after review 01MAF8WH2SS2BQY6V63ZB69DPM) (code tree bd41da7b33dca96634a960ae681ecfc4a8259b44) (brief sha256:39fcb08e2e90ce2749b65543fb560c3d083992159cae4193acc9b347bb1b541d)
