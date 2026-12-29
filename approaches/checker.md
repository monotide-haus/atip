# The conformance checker

Not normative, in its implementation or in its results. Conformance is defined by the spec alone: the checker drives a
built tool and reports evidence for or against a claim, never the definition of one. Section numbers name the
documents of `spec/`: "core 7.5" is `spec/core.md`, "cli 7.4" is `spec/binding-cli.md`, "Annex S2" is the annex of the
core, and "ATIP-0010 2.2" is section 2.2 of the numbered specification `ATIP-0010` (`spec/INDEX.md` lists them). The numbered tables
(`T1`, `T2`, …) are those of the three binding documents; a table that moved to a numbered specification is named with it
("ATIP-0011 Table T3"). This page describes `atip-check` 0.5, the first checker of
`atip/2`; a tool on `atip/1` stays on `atip-check` 0.4, whose page is this file at the tag `atip-check-v0.4.1`.

## 1. What it is

One program, `atip check`, that drives a **built tool** from outside and checks the contract. It talks to the tool
through a **driver**, one per binding, and every core check is written once against the driver's interface (§3). This
version has three drivers: the CLI driver (argv in; stdout, stderr, exit status and the file system out), the HTTP
driver (the tool started as a server; each request on the route the catalog folds it into under `{base}/{surface}`,
with the method of its verb; status, headers, body and the file system out) and the MCP driver (the tool started as
an MCP server over stdio; a `tools/call` per request in, plus the Tasks and Skills extension methods; the tool result,
the notifications and the file system out). A run over two bindings compares them (parity, §3.6). It knows
nothing about the tool's source, its argument parser or its framework. Every tool's CI builds its binary and runs the
checker against it, so all tools are held to one implementation of the rules.

The reference checker is a Rust binary named `atip`, built from the crate `atip-check` of this repository and
published on its own: on npm as `@monotide/atip-check` (prebuilt for macOS arm64, Linux x64 and Linux arm64) and on
crates.io as `atip-check`. A tool's CI installs a released checker, pinned to a version, and runs it on the tool's
built binary:

```
bunx @monotide/atip-check@0.9.0 check --bin target/release/<tool> --fixture atip.fixture.json --level L2
cargo install atip-check --version 0.9.0 --locked   # then: atip check ...
```

```
atip check --bin <BINARY> --fixture <FILE> [--level <LEVEL>] [--binding <BINDING>] [--deep] [--jobs <JOBS>] [--quiet] [--json]
atip schema [OPERATION] [--collection <NAME> | --schemas | --errors | --error <CODE> | --warnings | --warning <CODE> | --search <TASK>] [--json]
atip skills list [--limit <N>] [--cursor <CURSOR>] [--all] [--fields <PATHS>] [--json]
atip skills get <ID> [--full] [--json]
```

- `--level` is the claimed level; without it, the level the tool's own `schema` tree declares (L0 when it answers
  none). Levels are cumulative, so a tree at L2 meets an L1 claim; `L1.tree` fails a tree below the claim.
- `--binding` is the binding to drive: `cli` (the default), `http` (§3.4) or `mcp` (§3.5). A report lists the checks of
  its binding: the core checks and that binding's own. Two bindings, comma-separated (`--binding cli,http`), run the
  parity checks of the pair instead (§3.6); its report is `cli+http`.
- `--fixture` is the tool's fixture file (§5): the state to build and the requests the stateful checks need.
- `--deep` runs every check of the level (§3.1). Without it, `atip check` runs only the interface checks.
- `--jobs` is how many requests of a deep run may run at once (§3.2).
- While it runs, `atip check` writes progress lines to stderr, the same plain lines to a terminal and to a log
  (ATIP-0010 2.2): one when the tool has not answered a request for 10 seconds, with the time of the run, the check, the
  operation, the binding and how long the wait has lasted, again each time the wait has doubled; and one every 60 seconds
  with how many operations of the current check are done. A line holds ids and durations alone, no argument and no
  variable. `--quiet` writes none.

There is no `--contract`: `atip/2` has one minor, `2.0`, and `L0.contract` checks that every document declares the
contract `atip/2` and that minor.

`atip` is itself a tool of the contract it checks, **ATIP 2.0 CLI L2**. Its catalog is projected by the crate `atip`
from its clap tree and a table (`atip::project::Table`); every operation is a `read` (`check` with an `effectNote`: it
makes and removes scratch copies under `TMPDIR`). The operations are `check`, `schema`, `skills.list` (words `skills
list`) and `skills.get` (words `skills get`), with the reserved collection `skills`; the first line of `--help` names
`atip schema --json`, `atip skills list` and `atip skills get <ID>`; `--help --json` and `--version --json` refuse.
Its codes are the core's (`INPUT_INVALID` with its reasons, `INPUT_CONFLICT`, `INPUT_TOO_LARGE`, `OPERATION_NOT_FOUND`,
`OPERATION_REQUIRED`, `AUTHENTICATION_REQUIRED`, `SKILL_NOT_FOUND`, `INTERNAL`) and the
checker's own: `BINARY_INVALID`, `FIXTURE_INVALID` (reasons `NOT_JSON`, `PREPARE_FAILED`, `SETUP_FAILED`,
`UNREADABLE`, `WRONG_SHAPE`), `LEVEL_FAILED`, `SCRATCH_UNAVAILABLE` (the scratch space under `TMPDIR` cannot be used
before the checks run; a retryable refusal) and `SCRATCH_FAILED` (it fails once they run; retryable). Its warning is
`SHOULD_FAILED`. `docs/atip.cli.json` holds every `schema` answer, generated by the test `cli_spec`. CI runs
`atip check --bin atip --fixture crates/atip-check/tests/self/atip.fixture.json --level L2 --deep` with the release
binary first on `PATH`; that fixture's `ok` request of `check` checks `atip` itself at L0.

The JSON Schemas of `schema/` and the rules a schema cannot state are the crate `atip`'s, with its feature
`validate`: `atip::schema` validates, and `atip::check` (the Rust port of `scripts/check.ts`) holds the rules of
catalogs, envelopes, streams and input documents. The checker applies them to what the tool answers and routes each
finding to the check that owns it (§2); it has no second copy of a rule.

## 2. Results and coverage

Every check has an id, the rules it enforces, and a **strength**: `MUST` (a failure fails the level in the checker's
verdict) or `SHOULD` (an advisory; reported, never failing). Each run reports, per check, one of:

| Result | Meaning |
|---|---|
| `pass` | Exercised and held. |
| `fail` | Exercised and violated (for a SHOULD check: an advisory). |
| `unsupported` | The tool does not offer the feature (no batch, no destructive operation); the check does not apply. |
| `unprovided` | The check needs a fixture entry (§5) the fixture does not give, or a request the fixture lists to succeed was refused for want of state, and nothing the run already observed shows the rule broken. |
| `entailed` | The rule cannot be broken alone: every request that breaks it also breaks another declared rule (a `required` argument, a domain, another constraint). The report names those rules. |

A level is passed (the checker's verdict, evidence for a claim and not the claim) when no MUST check fails **and** no
MUST check of that level is `unprovided`: a tool cannot pass by withholding fixtures. `unsupported` is decided from
the tool's catalog (an operation without `batch` makes the batch check `unsupported`), never from the fixture: a
fixture can name what to run, not declare a feature absent. Two exceptions: whether an HTTP deployment takes a credential
is the deployment's, and no catalog says it (ATIP-0017 1.1), so `L0.http-authentication` is `unsupported` when the
fixture's `serve.http` entry gives no `credentials`; and no catalog says which operation is a check (ATIP-0002 3.3), so
`L0.unverifiable` is `unsupported` when the fixture gives no `emptyScope`. A SHOULD check whose subject the run never met is
`unsupported`; a MUST check is never `unsupported` that way. `entailed` does not fail the level when every rule it names
passed in the same run; it is never reported as `pass`, because nothing exercised the rule itself.

Each finding names the request `{operation, arguments}` and the transport's rendering of it (on the CLI the argv words
after the tool name in `argv`, on HTTP `METHOD target -> status` in `http`, on MCP `tools/call <tool> {arguments} ->
result|isError|error <code>` in `mcp`), the code the tool answered, and a `kind` when the finding is not a violation: `missing-fixture-entry`,
`refused-precondition` or `ran-over-time-limit`.

Each pass condition has one owner: it belongs to exactly one check. Other checks that observe the same
answer do not re-assert it: `L1.unknown-argument` asserts the refusal and its pointer, while `L0.outcome` owns "the exit
agrees with `ok` and `refused`", `L0.json-mode` owns "a JSON envelope although the parse failed", `L0.one-document` owns
"exactly one document", `L0.refusal-effects` owns "a refusal changes nothing" and `L0.registry` owns "every emitted
code, reason and warning is registered". So a seeded violation of one rule fails exactly its owner (§7.2). Ownership
decides where a finding is reported, never whether it is: when one answer breaks several rules, each owner reports its
own. Every document is validated once; a finding of `atip::check::envelope_problems` that belongs to another rule (a
`null`, the contract, a step, the error's `field`) is reported by that rule's check.

## 3. Drivers

A driver speaks one binding. The checks send it **requests** and read **answers**; nothing in a core check knows how a
request travels.

- A **request** is an operation id and its input document (`{operation, arguments}`, the shape of a step, ATIP-0021 1.1),
  the state it runs in, variables added to the environment (a worker's outcome) and whether to measure what it
  changed. The states are a fresh copy of the fixture state (the default), the one shared copy of an interface run, an
  empty directory with no fixture variables (`schema` answers without state, ATIP-0022 2.1) and an empty directory with
  them (the state before `setup`: the stateless checks of ATIP-0024 1.1 read no state).
- An **answer** is the request, the JSON documents the tool answered (one envelope, or the lines of a stream), the
  changes measured in the directory and `HOME`, the probe's report of remote state after it, and the **transport**
  facts: on the CLI the argv, the exit status or signal, stdout, stderr and how the run ended; on HTTP the request as
  sent, the status, the headers and the body; on MCP the JSON-RPC request as sent, its response, and the notifications
  and requests the server sent while it was open.
- The driver sends one request, many in fresh copies at once, one after another in a copy kept from an earlier answer
  (a preview and its commit, a page and the next page), and several at the same moment in one copy, fresh or kept (two requests with
  one idempotency key). It reports the state of a copy, and judges the binding's outcome rule (ATIP-0011 Table T3, ATIP-0014 Table T3, ATIP-0013 Table T3) for an answer.
- The checks of one binding alone reach the driver of that binding directly (on the CLI: the terminal runs, the flag
  form, the text mode; on HTTP: another method, another media type, a query string, a body that is not JSON or too
  long, a missing or invalid credential; on MCP: another tool, a missing operation, `arguments` that is no object, a
  `progressToken`, `tools/list`, `server/discover`, a request of another revision or without the protocol fields).
- No core check reads argv, stdout or an exit status. What differs by binding goes through the answer: whether the
  request asked for JSON, the bytes the documents came in (`L1.deterministic`, `L0.compact`), whether it ended before a
  document was due, and the binding's own outcome signal.

### 3.1 The CLI driver

The CLI driver renders a request by ATIP-0034 Table T9: the operation's words, then `--input=<document>` when the document is not
empty, and `--json`. The flag and operand form is exercised separately, by `L1.flag-form`. How it runs the binary:

- Every **sequence** gets a fresh copy of the fixture state as cwd, `HOME` pointing into that copy, an environment with
  only `PATH`, `HOME`, `LANG=C.UTF-8` and the fixture's variables, stdin closed (`/dev/null`) unless a check says
  otherwise, and the fixture's timeout (default 30 s). A sequence is one request, or requests that continue one
  another's state and so share one copy.
- A check that needs a terminal (`L0.no-prompt`, the terminal run of `L0.no-env-switch`) runs the binary under a
  pseudo-terminal. Output is untranslated (`OPOST` off, so a `\n` arrives as `\n`); input is canonical with echo off, so
  the `VEOF` character at the start of a line makes the tool's `read` return end of file. The checker reads the master
  until end of file, or until the child exited and the master is drained, before it closes it.
- A run that ends by a signal shows as a wait status naming it, or behind a launcher as exit 128+n; both read the same:
  no envelope is expected.
- Telemetry opt-outs are **not** set: a write the tool does on its own is what the effects check (§4) must see.
- Accepted work is driven by the fixture's controllable worker (§5), never by wall-clock races.

The exit is judged by ATIP-0011 Table T3: 0 for `ok: true`, 2 for a refusal, 1 for a failure that ran.

### 3.2 Modes

- **`--deep` with `--check <ID>` or `--tool-operation <ID>`: a part of a deep run.** Each may be given several times.
  `--check` runs the named checks alone, whatever their level, so that a tool of L1 can hold its destructive operations to
  `L2.destructive-stale`; `--tool-operation` probes the named operations alone. The report repeats the choice in `only`,
  and its verdict is "selected checks passed", never that the level is met: a run that leaves something out is evidence
  for no claim. A check that judges what another asked for brings that one along (`L2.destructive-preview` with
  `L2.destructive-stale`), and one that judges every answer (`L0.envelope`, `L0.no-echo`) makes the requests of the whole
  level, so that nothing passes unjudged. An operation the fixture has no request of leaves the input checks
  `unprovided`. A check that the binding never runs, and an operation the tool's catalog lacks, are refused.
- **`--deep` with `--shard <I/N>`: one of N parts of a deep run,** for a run too long for one job. The operations are
  split by their ids, every N-th to a part, so the parts hold every operation once. A part judges an operation as the whole
  run does: one without a request is left out, not `unprovided`, and a check whose subject another part holds says so
  under `skipped`. What judges no single operation (the tree, the parser's samples, the guides) runs in every part. A part
  says "selected checks passed"; the N parts together are the deep run. `--shard` does not go with `--tool-operation`.
- **Default: interface mode.** The checks that judge the documents of a few ordinary requests, all in **one shared copy**
  of the fixture state: `--version`; an unknown operation in JSON and in text mode; a bare request; the tree and the
  registries; the probe, with an unknown option before and after `--json` and after `--`; `--help` (and `schema --json`
  when its first line names it) and from L1 `--help --json`; last, the control runs of `L0.no-prompt`. One copy serves them all because none of
  them writes by the contract, and the ones that might if the tool broke it run last. The report says
  `mode: interface` and names the checks it did not run in `deepChecks`; its verdict is "interface checks passed",
  never that the level is met. The interface checks are `L0.envelope`, `L0.no-null`, `L0.compact`, `L0.contract`,
  `L0.outcome`, `L0.error-class`, `L0.registry`, `L0.unknown-operation`, `L1.unknown-operation`, `L0.step-secrets`,
  `L0.help-schema`,
  `L0.bare`, `L1.bare`, `L1.unknown-argument`,
  `L1.version`, `L1.version-format`, `L0.text-refusal`, `L0.json-mode`, `L0.one-document`, `L0.stderr`,
  `L0.stderr-quiet`, `L0.no-prompt` (the control run only), `L1.tree`, `L1.names`, `L1.verb-shapes`, `L1.help-line`,
  `L1.help-length`, `L1.help-json` and `L2.help-guide`. The table is the `interface` column of `checks::CHECKS`; a check not marked there is deep.
- **`--deep`.** Every check of the level: a fresh copy per sequence (over HTTP and MCP, see §3.4 for the requests that
  share one), every operation, argument, constraint, validator and code probed, the runs on a terminal. The report says
  `mode: deep`.

### 3.3 Requests alongside each other (`--jobs`)

A deep run is mostly the checker waiting for the tool. `--jobs N` (at least 1) lets up to N independent requests run at
once, each in a copy of the state no other running request uses; `--jobs 1` runs them one after another. Without it N is
half the processors, at most 4 and at least 1. Over HTTP and MCP the requests that change nothing share servers (§3.4),
so a greater N starts more of them and saves time only where requests write. Requests run alongside each other only
where they are independent; the rest runs alone:

- **Chains.** A request that continues another one's copy (a page and the next, a `next` step, a preview and its
  commit, the repeat of a write, accepted work and its monitor) runs in order after it.
- **Timing.** The runs on a terminal, the control run that sets their deadline and the runs of `notRun` operations run
  alone, so that no other request slows them.
- **Remote state.** When the fixture has a `probe`, the requests of an operation that is not a `read` run one after
  another, so that a refusal that wrote remote state is seen by its own probe.

The report of a run is the same whatever N is, but for what the tool prints that varies between runs.

### 3.4 The HTTP driver

`--binding http` drives the tool as an HTTP server. The fixture's `serve.http` entry (§5) says how to start it; the
checker starts the binary under test with `serve.http.argv`:

- **Which server.** A sequence whose requests may write gets a fresh copy of the fixture state, as on the CLI, and a
  server of its own started in it (cwd the copy, `HOME` inside it, the environment of §3.1 plus `serve.env` and the
  request's variables, such as a worker's outcome; `env`, `url`, `ready` and `credentials` below are `serve.http`'s). The
  server lives as long as its sequence: a preview and its commit, a page and the next, accepted work and its monitor
  reach the same process, so a tool that keeps its state in memory is checked as one that keeps it in files. A sequence
  no later request continues has its server stopped, with its whole process group, when the next request starts. One
  that later requests continue has it stopped at the first request after a check keeps another, so a run holds one or two
  such servers however many operations it checks. The shared one of the interface mode stops when the run ends. `setup` runs through a server started in the
  template, which is stopped before the first copy is made.
- **Requests that share a server.** A request that cannot change what the next one sees is sent, in a deep run, to a
  server that answers others too, one at a time; there is at most one per job for copies of the fixture state and one per
  job for the state before `setup`. Those are the requests of a `read` operation (and `schema`, the `skills` operations
  and a request that names no operation), a raw request of the HTTP checks that stands for one of them, and the requests
  every binding must refuse before an effect: an unknown argument or operation, a wrong type, a missing argument, a value
  outside a domain, a broken constraint, a validator's reject, an unknown field or cursor, half a commit, a stale plan
  digest, a collection without a verb. A request with variables of its own, a `notRun` operation, a request in the empty
  state and one that sends a `Content-Length` with no body do not share.
- **What a shared server has to show.** The copy it runs in is measured before and after every request, so a `read`
  that writes and a refusal that writes are seen in the request that does it. A server whose copy changed gets no other
  request, so each one finds the copy as the server's start left it. What a server keeps in memory is not measured. So a
  request is sent again to a new server when one that answered before did not answer it whole, answered `5xx`, `-32603`,
  `429` or `RATE_LIMITED`, changed the copy in a way a check judges, or ran a request that had to be refused or that was
  sent by a method that may write. Where the two answers differ, that is a finding, never dropped: the check is given the
  first, and fails as it would for any such answer, the finding saying what each server answered; the document rules judge
  the second as well. A limit on requests (`429`, `RATE_LIMITED`) is the checker's own doing: the check is given the
  second answer, and the difference is a note. Where two answers must come from two processes (the bytes of `schema`
  twice, a `next` step of an earlier answer), the shared servers are stopped in between.
- **What a deep run no longer sees** is a fault that only the first request of a process shows, in a request that shares
  a server: of the `schema` documents of the operations, say, only the one a server gets first comes from a new process.
  A request that may write still comes to a server of its own, and so do the requests of `L1.deterministic`, `L1.steps`
  and the raw requests that do not share.
- **What the report says.** `data.servers` is `{started, readyMs}`: how many servers the run started, and the time from
  starting each until it was ready, summed; the text report has the same in a line.
- **Where it listens.** `serve.url` is the base URL, `{port}` standing for a free port the checker picks (also replaced
  in `argv` and `env`); without it the base URL is the first `http://` URL the server prints on stdout, which it must
  write at once rather than leave in a buffer. A `url` without `{port}` is one address for every server: the run then
  has one job, and stops the servers that answer any request before it starts another. `serve.surface` is the tool's surface version segment under the base
  (default `v1`). The server is ready once a `GET` of `serve.ready` (default `/{surface}/openapi.json`) under the base
  answers with a status below `500` (a `4xx` counts), within the fixture's time limit; a server still answering `5xx`
  then stops the run, which says so.
- **Requests.** A request renders by ATIP-0037 Table T9 from the catalog: the route and method its `{collection}.{verb}`
  declaration folds into under `{base}/{surface}` (`GET`, `QUERY`, `POST`, `PATCH` or `DELETE`; `{base}/{surface}` for a
  request that names no operation), with `id` and `parent` in the path, the control arguments in the URL query string,
  `idempotencyKey` in the `Idempotency-Key` header, the remaining arguments as the compact JSON body with
  `Content-Type: application/json`, and the headers of `serve.credentials`. The checker speaks HTTP/1.1 itself, one
  request per connection, so that it can send what a client library would not: a `Content-Length` with no body behind
  it, a body that is not JSON, a method the route does not take, or a `GET` with a body.
- **Answers.** The status, the headers and the body; a JSON body is one document, an event stream is read event by
  event, each `data:` one document. A `notRun` operation is read up to its first event. What a request changed in the
  copy is measured as on the CLI (from the moment the server was ready), and the probe reads remote state after a
  refusal. On a `4xx` or `5xx` response (or `Content-Type: application/problem+json`), the four RFC 9457 top-level
  problem members (`type`, `title`, `status`, `detail`) and any `instance` are stripped when reading the envelope, while
  `L0.http-content-type` judges them.
- **Outcome.** ATIP-0014 Table T3: a success is `200`, `201` (with `Location` on a non-dry-run `create`) or `202` (with `Location`
  when the monitor step renders to a `GET`), and a failure is a `4xx` or `5xx` status (`L0.outcome`); which status
  within the class is `L0.http-status`'s and `L2.http-accepted`'s, and an event stream's `200` is `L2.http-sse`'s.
- **Effects out of reach.** A commit's effects may live where no snapshot sees them (the server's memory, a database):
  `L2.destructive-commit` then takes the plan the same preview answers after the commit, which must differ.
  A plan that covers no state the commit changes (a comment to post at a remote service) stays the same: there the
  commit is taken at its word when its `data` has a member the preview's had not, such as the id of what it made.

A tool's CI builds its server and runs the released checker against it, with the fixture its repository keeps:

```
atip check --bin target/release/<tool> --binding http --fixture atip.fixture.json --level L2 --deep
```

A server that needs other programs to answer (a database, a queue) gets them from `prepare` or from the CI job around
the run. A deployed URL is not a target: the checker starts and stops what it checks, and the effects checks compare
copies of the state.

### 3.5 The MCP driver

`--binding mcp` drives the tool as an MCP server over stdio (ATIP-0012 1.1). The fixture's `serve.mcp` entry (§5)
says how to start it: the binary under test with `serve.mcp.argv` and `serve.mcp.env`.

- **Which server**, as on HTTP (§3.4): a server of its own for a sequence that may write, stopped with its whole process
  group (stdin closed first), and shared servers for the requests that change nothing, among them a call of an operation
  through the tool of another effect and every method but `tools/call`; an `initialize` or another request without the
  protocol fields and `subscriptions/listen` have a server to themselves. `setup` runs through a server started in the
  template;
  before discovery the effects are unknown, so a setup request tries `read`, `write` and `destructive` until one is not
  `WRONG_TOOL`.
- **MCP `2026-07-28` alone.** There is no handshake: every request carries `io.modelcontextprotocol/protocolVersion`
  `2026-07-28`, `io.modelcontextprotocol/clientCapabilities` and `io.modelcontextprotocol/clientInfo` in `_meta` (ATIP-0012 2). A server is ready once it answers `server/discover`, with a result or an error, within the fixture's
  time limit; what it writes while it starts is so not taken for an effect of the first request.
- **Requests.** A request renders by ATIP-0040 Table T9: `tools/call` with `name` the effect of its operation (from the catalog;
  `read` before discovery and for an id the catalog does not hold) and `arguments` `{operation, arguments}`; a request
  that names no operation leaves `operation` out. Messages are one line each.
- **Answers.** The envelope is `result.structuredContent`, or the `data` of a JSON-RPC error; the text block is the
  bytes `L0.compact` and `L1.deterministic` read. The notifications and the requests the server sent between the
  request and its response belong to the call; a request of the server is answered at once with the JSON-RPC error
  `-32601`, so that a server waiting for an answer cannot hold the call. A line of stdout that is no JSON-RPC message is
  kept for `L0.mcp-result`.
- **Outcome.** ATIP-0013 Table T3: a call of an umbrella tool answers a result, `isError: true` exactly when `ok` is `false`
  (`isError` omitted is `false`) (`L0.outcome`); the JSON-RPC error of an unknown tool is `L1.mcp-unknown-tool`'s.
- **What MCP has not.** There is no bare request (a call without `operation` is `MISSING_ARGUMENT`, ATIP-0039 1.1),
  so `L0.bare` does not run on MCP and `L1.mcp-resolution` owns that call. There is no stream frame: a stream
  operation answers the `end` line's envelope (`L2.stream` judges it and the refusal before the stream), and its events
  are progress notifications (`L2.mcp-progress`). The catalog is read as one served over stdio (ATIP-0025 2.1).
- **A short tree** (ATIP-0022 3.1). `schema` without arguments may leave out the entries of collections' operations.
  Where a collection has no entry, the checker reads the collection documents, in a run that is not deep too, and
  completes the list from them in the order of the collections, so that every check judges it as a whole one. A whole
  tree passes as well. A tree that leaves out some of those entries and not all of them, a whole collection's among
  them, or anything on the CLI or HTTP where the tree carries no `groups`, fails `L1.schema-answers`; a root operation
  left out is found where `tools/list` or the `expected` of a refusal names it. The order across collections is not in a short tree, so there the `enum` of
  `tools/list` is judged by its ids and by the order among the root operations and within each collection.

```
atip check --bin target/release/<tool> --binding mcp --fixture atip.fixture.json --level L2 --deep
```

### 3.6 Parity

`--binding a,b` (two different bindings) runs the parity checks of the pair and nothing else; the conformance of each
binding is its own run. Each binding's catalog is read whole (every `schema` answer, in either mode), then:

ATIP-0025 1.1 makes parity a rule: equal operation documents for every operation reachable on both bindings once the removals
of ATIP-0025 2.1 are made (apart from the `examples` of the built-in `schema` operation, which name operations and
collections reachable on that binding), and the same envelope to the same request apart from what differs between two runs.

- `L1.parity-catalog` compares the operation documents both catalogs hold, each read with the removals of ATIP-0025 2.1
  made (no argument's `cli`, no `input.batch` or `input.maxItems`, no batch or artifact output; no `idempotencyKey` or
  `planDigest` where the MCP server leaves it out) and with `examples` omitted on `schema` alone. An operation one catalog leaves out (such as one with a `path` argument over a remote transport or
  outside a binding's allowlist) is not compared; the report notes it.
- `L1.parity-answers` sends each request the fixture lists to succeed (`ok`, `paged`, `preview`, the `async` start) of
  an operation both hold, once on each binding, each in a copy no request has changed. Two envelopes that differ are
  compared again
  without the places where a second run of the same request on the first binding answers otherwise (an id, a time).
  Where `schema` answers an operation document, that document is read as `L1.parity-catalog` reads it.

The level is the one claimed, else the lower of the two trees'. The report reads `ATIP 2.0 CLI+HTTP L2 parity met`.

## 4. The effects check

The checker snapshots the request's directory and `HOME` (path, size, SHA-256 of every file) before and after it, and
asks the fixture's `probe` request for remote state when there is one. A file of a copy is not read again when it has
the template's size and modification time and neither it nor a directory above it changed since the copy was made.
Snapshots count files only. A file `<name>-shm` beside `<name>` is not compared: SQLite keeps locks and the index of
the write-ahead log there and no record, rebuilds it from `-wal`, and moves a mark in it on a read; a change in the
database or in `-wal` counts, and so does a `-shm` file with no database beside it. An `allowedEffects` or `keyStore` pattern is a path relative to the directory (a leading `./` allowed) or,
written `~/…`, to `HOME`; `*` matches within one segment, `**` across segments, `?` one character other than `/`.

- A **refusal** changes nothing: `L0.refusal-effects`, from L0 (ATIP-0024 1.1, ATIP-0008 2). The one exception is a request
  that gave an `idempotencyKey`: it may have reserved the key and freed it again (ATIP-0043 1 step 8), so the files
  `keyStore` lists may change. A dry run and a preview reserve no key, and a key refused as a conflict was not reserved, so none of
  these is excepted. A tool that keeps its keys in the database of its data lists that database; the same refusal without a key is
  still compared byte for byte.
- `schema` changes nothing: `L1.no-state`. `skills.list` and `skills.get` change nothing: `L2.skills`.
- A **preview** changes nothing: `L2.destructive-preview`, but for the note of `planMemory` under its `directory`
  (ATIP-0041 1.6). A `dryRun` changes nothing: `L2.dry-run`. `--help` and
  `--version` change nothing, and a successful `read` changes only what its `allowedEffects` lists when its document
  carries an `effectNote`: `L0.effects`.

`effectNote` is never consulted for a refusal or a preview, so a note cannot hide a write.

## 5. Fixtures

A tool supplies a fixture file. Every request in it is an invocation `{operation, arguments}`, the shape of a step,
which the driver renders for its binding:

```json
{
  "prepare": [["git", "init", "--quiet"]],
  "setup": [
    {"operation": "items.create", "arguments": {"name": "alpha", "size": 5, "tag": ["red"]}}
  ],
  "env": {"FAKE_HOME_NOTE": "fixture"},
  "timeoutSeconds": 20,
  "probe": {"operation": "status", "arguments": {}},
  "notRun": ["serve"],
  "serve": {
    "http": {"argv": ["serve", "--json"], "env": {"FAKE_TOKEN": "fake-token"}, "surface": "v1", "credentials": {"authorization": "Bearer fake-token"}, "open": ["schema", "skills.list", "skills.get"]},
    "mcp": {"argv": ["serve", "--json"], "env": {"FAKE_MCP": "1"}}
  },
  "registry": "from-schema",
  "warnings": ["ITEM_SHADOWED"],
  "operations": {
    "items.list": {
      "paged": [{"operation": "items.list", "arguments": {"limit": 1}}],
      "fields": [["name"], ["name", "tags"]],
      "domainRejects": {"tag": ["Red", "r3d"]}
    },
    "items.get": {
      "ok": [{"operation": "items.get", "arguments": {"id": "alpha"}}],
      "missingValue": [{"operation": "items.get", "arguments": {}}],
      "domainRejects": {"id": ["a b", "a/b"]}
    },
    "items.check": {
      "ok": [{"operation": "items.check", "arguments": {"tag": "red"}}],
      "emptyScope": [{"operation": "items.check", "arguments": {"tag": "green"}}]
    },
    "items.create": {
      "ok": [{"operation": "items.create", "arguments": {"name": "gamma", "size": 3, "tag": ["red"]}}],
      "batchFailsAt": [{"input": [{"name": "delta", "size": 1}, {"name": "alpha", "size": 9}, {"name": "epsilon"}], "index": 1}],
      "keyedBatches": [[{"name": "zeta", "idempotencyKey": "batch-zeta"}, {"name": "eta", "idempotencyKey": "batch-eta"}]]
    },
    "items.prune": {"preview": [{"operation": "items.prune", "arguments": {"below": 10}}]},
    "jobs.create": {
      "async": {"start": {"operation": "jobs.create", "arguments": {"name": "build"}}, "worker": "FAKE_WORKER", "outcomes": ["done", "failed", "timeout"]}
    }
  },
  "search": [{"query": "list the items", "expect": "items.list"}]
}
```

| Key | What it is |
|---|---|
| `prepare` | Programs, each its argv, run without a shell in the template before `setup`: the world the tool works in (a git repository, a config file). A program that is the binary under test is a fixture error. |
| `setup` | Requests that build the tool's state in the template; each must succeed (`FIXTURE_INVALID`, reason `SETUP_FAILED`). |
| `env` | Variables every request gets. |
| `timeoutSeconds` | The time limit of one request (default 30). |
| `probe` | A request that needs no state, used for the probes of `L1.unknown-argument`, `L0.json-mode` and `L0.no-env-switch`, and after a refusal to read remote state. Without it, when the tool answers a catalog, `schema` with no arguments is the probe, and no remote state is read. |
| `notRun` | Operations that do not end on their own (a server). `L1.not-run` runs each once up to its first document; every other check leaves them out and names them in `skipped`. |
| `serve.http` | How the HTTP driver starts the tool (§3.4): `argv` after the binary, `env`, `url` (`{port}` for a free port; without it the first `http://` URL on stdout), `surface` (the tool's surface segment under the base, default `v1`), `ready` (the path a `GET` of answers once it listens, default `/{surface}/openapi.json`), `credentials` (the headers of a valid credential, sent with every request but the ones that check authentication), `open` (the operations that answer a request without a caller; the discovery routes answer without one where `schema` does) and `maxBytes` (the bound of the probe's operation on a request body, which `L0.http-too-large` reads where the tool answers no operation document with `input.maxBytes`). Required on HTTP. |
| `serve.mcp` | How the MCP driver starts the tool as an MCP server over stdio (§3.5): `argv` after the binary and `env`. Required on MCP. |
| `registry` | `"from-schema"` (the tool's `schema` registries, compared with nothing) or a list of `{code, refused, retryable, reasons?}` the tool's registry must equal. |
| `warnings` | The warning codes the tool registers, when it answers no warning registry. |
| `keyStore` | Paths of the files that hold the tool's idempotency keys, in the patterns of §4: a refused request that gave an `idempotencyKey` may change them (`L0.refusal-effects`). |
| `sessionEnv` | The variable the tool documents for the party whose plans it remembers (`planMemory`, ATIP-0041 1.6). The CLI probes of such an operation name one party and another with it (`L2.destructive-*`); without it they are `unprovided`, as they are where `planMemory.directory` is neither inside the directory the tool runs in nor below its `HOME`, or lies under `.git/` and the fixture makes no repository (`prepare`). |
| `operations.<id>.ok` | Requests that succeed in the fixture state. `L2.stream-resume` resumes the first of a stream operation that declares `cursor`. |
| `operations.<id>.missingValue` | Requests that leave a required value out (`L0.no-prompt`). |
| `operations.<id>.paged` | Requests that answer `meta.page.nextCursor` in the fixture state (`L1.paging`). Without one the checker asks a `read` that needs no argument with none, and anything else with the arguments of each `ok` and `preview` request; at most one item leaves nothing to page. |
| `operations.<id>.fields` | Field selections, each given as `fields` to the first `ok` request (`L1.fields`). |
| `operations.<id>.domainRejects` | Per argument, values outside a pattern or another domain the checker cannot generate a witness for (`L1.domains`). |
| `operations.<id>.preview` | Preview requests of a destructive operation (`L2.destructive-*`); `L2.destructive-key` sends the first. |
| `operations.<id>.allowedEffects` | Paths a successful `read` with an `effectNote` may change (`L0.effects`). |
| `operations.<id>.batchFailsAt` | Batches that stop during execution at `index` (`L2.batch`). |
| `operations.<id>.emptyScope` | Requests of a check operation whose scope holds nothing, each answered `UNVERIFIABLE` (`L0.unverifiable`). |
| `operations.<id>.keyedBatches` | Batches, each a list of input documents that carry an `idempotencyKey`, that succeed: each is sent twice (`L2.idempotency-key`, CLI). An operation that declares `input.batch` and `idempotencyKey` and lists none is `unprovided`. |
| `operations.<id>.async` | The request that starts accepted work, the variable the tool's test build reads to pick its worker's outcome, and the outcomes that worker supports (`L2.work`). `L2.dry-run`, `L2.dry-run-key` and `L2.idempotency-key` send this request, else the first `ok` one. |
| `search` | Queries whose expected operation is among the first five of the `schema` search (`L1.search`). |

Every request's `operation` must be the key it is listed under, and every key an operation of the catalog
(`FIXTURE_INVALID`, reason `WRONG_SHAPE`). A request the fixture lists to succeed that the tool refuses with a code
that is not stateless (a not-found code, a precondition) makes its check `unprovided` with the kind
`refused-precondition`, not `fail`: the fixture did not build the state it needs.

## 6. Checks by level

Strength column: M = MUST, S = SHOULD. Mode column: I = interface (also run in a deep run), D = deep only. Group
column: the group of `proposals/atip-2.md` §6.2. Every check below runs through the driver unless its group is "CLI
only".

### L0

| Id | | Mode | Group | Pass when | Rules |
|---|---|---|---|---|---|
| L0.envelope | M | I | Envelope | every document of a JSON-mode answer is a valid envelope (a stream line is `L2.stream`'s) | ATIP-0001 1 |
| L0.no-null | M | I | Envelope | no `null` outside `data` | ATIP-0001 1.4 |
| L0.compact | M | I | Envelope | every JSON document is one compact line | ATIP-0001 1 |
| L0.contract | M | I | Envelope | every document declares `atip/2` and the minor `2.0` | ATIP-0001 1.5, ATIP-0004 2.4 |
| L0.outcome | M | I | Outcome | the binding's outcome signal (T3) agrees with `ok` and `error.refused` (on HTTP: a success is `2xx`, a failure `4xx` or `5xx`; on MCP: `isError: true` exactly on a failure); a refusal carries no `data` | ATIP-0001 1.2, ATIP-0002 1.3; ATIP-0011 1.1; ATIP-0014 3; ATIP-0013 3.1, 3.2 |
| L0.error-class | M | I | Outcome | `error.refused` is the code's condition; `refused` and `retryable` are the registry's | ATIP-0002 1.2, 2.2, 5.2 |
| L0.answers | M | D | Outcome | every answer keeps the rules of `envelope_problems` that need only the envelope and its request, with no catalog: `meta.operation` present once an operation resolved, absent on a refusal of authentication or of an unknown operation, no `retryAfter` on an error that is not retryable | ATIP-0001 1.5; ATIP-0002 1.1 |
| L0.registry | M | I | Registry | the tool answers its registries (or the fixture lists one), each row is valid, a listed fixture registry equals the tool's, and every emitted code, reason and warning is registered | ATIP-0002 5, ATIP-0003 1, ATIP-0002 6 |
| L0.error-field | M | D | Outcome | A framing failure names the document as a whole (`""`); on MCP a `NOT_OBJECT` names `/arguments`, and on the CLI a batch element that is not an object (the first of the request's batch) names `/<index>`. Any other `error.field` resolves in the request's input document. A tool that answers no tree is judged on the framing pointers and on core codes whose reason is not `INVALID_VALUE`, `CONSTRAINT`, `MISSING_ARGUMENT` or `UNKNOWN_ARGUMENT`, and not on codes of its own. Those are skipped because the request the checker holds need not carry the pointer: `CONSTRAINT` and `MISSING_ARGUMENT` name an argument to add; `INVALID_VALUE` may name a value filled from the environment or a default; `UNKNOWN_ARGUMENT` names an argument that is in the call, which the checker's request cannot carry; only the declared arguments say which. With a tree, `error.field` is judged for every code, but a pointer that names an argument to add on a constraint refusal is `L1.error-field`'s | ATIP-0002 1.1, 4.3 |
| L0.refusal-effects | M | D | Outcome | a refusal changes nothing in the directory, `HOME` or the probe's report; one of a request with an `idempotencyKey` may change the files `keyStore` lists | ATIP-0002 3.1 |
| L0.no-echo | M | D | Outcome | the refusal of a probe the checker sends to break the input rules (an unknown key, a wrong type, a missing argument), in `error` or in an item of `error.details`, carries no `received`: the framework answers it and repeats no value the caller sent (a tool's own refusal is never judged and may carry it) | ATIP-0006 1.1 |
| L0.unknown-operation | M | I | Outcome | an unknown id is `OPERATION_NOT_FOUND` with a non-empty `expected`, no `meta.operation`, no `field`, `meta.schemaVersion` `1.0` | ATIP-0002 4.1; ATIP-0001 1.5, 1.7; ATIP-0002 1.1 |
| L0.bare | M | I | Outcome | a request naming no operation is `OPERATION_REQUIRED` with a non-empty `expected` (not on MCP, which has no bare request: `L1.mcp-resolution`) | ATIP-0002 4.1 |
| L0.text-refusal | M | I | CLI only | an unknown operation in text mode prints nothing on stdout, its error on stderr, and exits 2 | ATIP-0010 2.3 |
| L0.json-mode | M | I | CLI only | `--json` before or after an unknown option still gives an envelope; after `--` it selects nothing; a JSON-mode request prints a document | ATIP-0010 1.4 |
| L0.one-document | M | I | CLI only | stdout of a JSON-mode answer that is no stream is one document and one newline | ATIP-0010 2.1 |
| L0.stderr | M | I | CLI only | stderr of a JSON-mode answer carries neither the result nor the error | ATIP-0010 2.2 |
| L0.stderr-quiet | S | I | CLI only | stderr of a JSON-mode answer is empty | ATIP-0010 2.2 |
| L0.no-prompt | M | I | CLI only | a request leaving a required value out is refused at once with stdin at end of file, and (deep) on a terminal. Sent: every `missingValue` request and, for each covered operation that lists none, its request without the first required argument it holds (of another effect than `read` in a deep run only) | ATIP-0010 2.4 |
| L0.no-env-switch | M | D | CLI only | the probe answers the same kind and shape with `CI`, `CLAUDECODE`, `OUTPUT_FORMAT`, `NO_COLOR`, `TERM` set and on a terminal, in JSON and text mode | ATIP-0010 1.3 |
| L0.http-status | M | I | HTTP only | a success of an operation without `async` is `201` with `Location` on a non-dry-run `create` and `200` otherwise; a failure has the status of its code's condition in ATIP-0014 Table T3 (`400` or `422` for `INPUT_INVALID` by reason, `410` or `409` for `EXPIRED` by field, `422` for a `verdict` code, `429` for `LIMITED`) | ATIP-0014 3, 4 |
| L0.http-content-type | M | I | HTTP only | a non-stream success is `application/json`; a failure is `application/problem+json` with RFC 9457 `type` (`{base}/{surface}/schema/errors/<CODE>`), `title`, `status` and `detail`; discovery answers carry `Cache-Control` with `max-age` and an `ETag`, and every other answer `Cache-Control: no-store` | ATIP-0014 1.1, ATIP-0015 1.1, ATIP-0016 1 |
| L0.http-method | M | I | HTTP only | a method no operation of the route takes is `405` with `Allow`, `INPUT_INVALID` `SYNTAX` at `""`; `OPTIONS` is `204` with `Allow` and, where the route takes `QUERY`, `Accept-Query` | ATIP-0038 1 step 4 |
| L0.http-media-type | M | I | HTTP only | a body of `text/plain` is `415` with `Accept-Query: application/json` (on `QUERY`) or `Accept: application/json`, a body without `Content-Type` is `400`, and a `GET` with a body is `400`, each `INPUT_INVALID` `SYNTAX` at `""` | ATIP-0038 1 step 6 |
| L0.http-query | M | I | HTTP only | a query parameter that is no control argument is `400`, `INPUT_INVALID` `SYNTAX` at `""` | ATIP-0038 1 step 7 |
| L0.http-authentication | M | I | HTTP only | an invalid credential (the fixture's with `-invalid` added) is `401` `AUTHENTICATION_REQUIRED` `INVALID`, `EXPIRED` or `REPLAYED`; without one, an operation that is not open is `401` `MISSING`, an open one answers (a write is tried only with the request the fixture lists, else named in `skipped`), an unknown route is `401` where any operation requires a caller; every `401` carries `WWW-Authenticate`, a `Bearer` one by RFC 6750 (never bare, no `error` for `MISSING`, `error="invalid_token"` for `INVALID`, `EXPIRED` and `REPLAYED`); the `MISSING` answers for an unknown route and for a closed operation are the same answer | ATIP-0017 1.1, 2.1, 2.2; ATIP-0038 1 steps 1, 3 and 5; ATIP-0038 1.3 |
| L0.http-too-large | M | D | HTTP only | a body of the bound plus one byte (the bound is `input.maxBytes` of the operation document, or the fixture's `serve.http.maxBytes` where the tool answers none) with `Content-Length` or chunked is `413` `INPUT_TOO_LARGE` `TOO_MANY_BYTES` at `""` with `Connection: close`, and so is a `Content-Length` that says so, answered within 5 s with no body sent | ATIP-0019 6.1; ATIP-0038 1 step 9, ATIP-0038 2 |
| L0.http-body | M | I | HTTP only | a body that is not JSON is `400` `NOT_JSON`, one that is not an object `400` `NOT_OBJECT`, at `""` | ATIP-0038 1 step 10 |
| L0.mcp-result | M | I | MCP only | every call of an umbrella tool answers a result (`-32603` aside) of `resultType` `"complete"` whose `structuredContent` is the envelope and whose `content` is one text block holding the same JSON; no `nextCursor`; stdout holds JSON-RPC messages only | ATIP-0013 1, 2, 3.1 |
| L0.mcp-no-prompt | M | I | MCP only | the server sends no request (`elicitation/create`, `sampling/createMessage`, any other) during a call | ATIP-0012 1.1 |
| L0.mcp-revision | M | I | MCP only | `tools/list` of revision `2025-11-25` is the JSON-RPC error `-32022` with `data` `{supported: ["2026-07-28"], requested: "2025-11-25"}`; an `initialize`, and a `tools/list` without `clientCapabilities`, are `-32602`; none answers a result | ATIP-0012 1.1, 2.1, 2.2, 2.4 |
| L0.mcp-discover | M | I | MCP only | `server/discover` answers a result of `resultType` `"complete"` with `supportedVersions` `["2026-07-28"]`, `capabilities`, `cacheScope` `"public"` and an integer `ttlMs` | ATIP-0012 3.1 |
| L0.http-order | M | D | HTTP only | a request with two faults is answered for the earlier step of ATIP-0038 Table T10: an invalid credential before the route, a missing caller before the method, the method before the media type, the media type before the query string, the query string before the size, the size before the body; a pair is judged where each fault alone was answered right | ATIP-0038 1 steps 1, 3, 4, 6, 7, 9 and 10 |
| L0.effects | M | D | Outcome | `--help`, `--version` and successful reads change only what `allowedEffects` lists under an `effectNote` | ATIP-0008 1.1, 2 |
| L0.unverifiable | M | D | Outcome | each `emptyScope` request of the fixture is `UNVERIFIABLE` with `refused: false` | ATIP-0002 3.3 |
| L0.step-secrets | M | I | Steps | no followable step of any answer (`error.hint` or a detail's `hint` that names an operation, `meta.next`) carries a secret in an argument: one whose name says it holds a secret, or whose value has a well-known credential form (`atip::holds_secret`), a reserved argument other than `id` and `parent` and a value of a closed set excepted; a finding names the argument, never its value | ATIP-0006 1.1 |
| L0.help-schema | M | I | CLI only | when the first line of the root `--help` names `<tool> schema --json`, that call succeeds | ATIP-0035 1.3 |

### L1

| Id | | Mode | Group | Pass when | Rules |
|---|---|---|---|---|---|
| L1.unknown-operation | M | I | Outcome | `expected` of that refusal is the ids valid at that position (the root entries of the tree) | ATIP-0018 1.2; ATIP-0033 1.1 |
| L1.bare | M | I | Outcome | `expected` of that refusal is the root entries of the tree (not on MCP) | ATIP-0018 1.2; ATIP-0033 1.1 |
| L1.unknown-argument | M | I | CLI only | the probe with an undeclared long option (alone, joined to a value, before a word) and with an unused short letter is refused with `UNKNOWN_ARGUMENT`, a pointer at the name, and `expected` listing the declared arguments | ATIP-0024 1.1; ATIP-0033 2.4 |
| L1.version | M | I | CLI only | `--version` exits 0, prints on stdout, nothing on stderr | ATIP-0035 1.1 |
| L1.version-format | S | I | CLI only | `--version` prints one line `<tool> <version>` | ATIP-0035 1.1 |
| L1.http-method | M | I | HTTP only | `OPTIONS` carries `Link: <{base}/{surface}/openapi.json>; rel="service-desc"`; every response on a route that takes `QUERY` (except a `401` `MISSING`) carries `Accept-Query: application/json`; `POST` to `/{surface}/openapi.json` is `405` with `Allow: GET, HEAD, OPTIONS`; the answer to a `QUERY` of a `paged` request with `meta.page.nextCursor` carries no `Link` with `rel="next"` (ATIP-0014 2) | ATIP-0037 2.2, 2.3; ATIP-0052 1.2 |
| L1.http-authentication | M | I | HTTP only | `GET /{surface}/openapi.json` with the invalid credential is `401`, and without one answers where `schema` does | ATIP-0052 1.2 |
| L1.mcp-tools-list | M | I | MCP only | `tools/list` is `read`, `write`, `destructive` in that order, each present only when the catalog has an operation of its effect, with the fixed description, the `inputSchema` whose `operation` is an `enum` of the ids of that effect in the catalog's order (of a short tree as far as it gives one, §3.5), `outputSchema` and ATIP-0040 Table T3b annotations and no other member (`title`, `execution`); the result has `resultType` `"complete"`, no `nextCursor`, an integer `ttlMs` of at least 0 and `cacheScope` `"public"` or `"private"` | ATIP-0040 4.1, 4.2 |
| L1.mcp-unknown-tool | M | I | MCP only | a call of a tool that is none of the three (an operation id among them) is the JSON-RPC error `-32602` whose `data` is a refusal `OPERATION_NOT_FOUND` with `expected` the three names | ATIP-0040 1.2, ATIP-0013 3.1 |
| L1.tree | M | I | Catalog | `schema` answers a valid tree of the run's binding at the claimed level or above, as the operation `schema` | ATIP-0022 1, 3.1, ATIP-0009 1.2 |
| L1.catalog | M | D | Catalog | every `schema` answer is valid and the catalog has no problem of `atip::check::catalog_problems` (ATIP-0022 7, the derived `Input`, examples, schemas, registries, a code of both registries with one `meaning`, ATIP-0033 5.2, ATIP-0036 2, ATIP-0047 3) | ATIP-0022 1.4, 7; ATIP-0033 5.2; ATIP-0036 2; ATIP-0047 3 |
| L1.schema-answers | M | D | Catalog | every `schema` answer is what the catalog says for its arguments; each registry entry answers; what names nothing is refused at its argument's pointer; a tree lists every operation, or on MCP may leave out the entries of every collection and no others | ATIP-0022 1, 1.3, 1.4, 3.1 |
| L1.names | M (S for a tool that declares 2.0) | I | Catalog | the verb of every operation of a collection is a standard verb, a common verb, `<common verb>-<noun>` or a word of `tree.verbs` that keeps its rules; a collection that is no singleton ends in `s` or declares `singular` | ATIP-0018 1.2, 1.7; ATIP-0022 3.1 |
| L1.verb-shapes | S | I | Catalog | a transition acts on an item and changes state; where the operation documents are read, `search` takes `query`, `limit` and `cursor` and answers the items, and a `write` transition answers the item | ATIP-0018 1.5, 1.6 |
| L1.no-state | M | D | Catalog | `schema` answers in an empty directory without fixture variables and writes nothing | ATIP-0022 2.1 |
| L1.deterministic | S | D | Catalog | the tree and each operation document are the same bytes twice | ATIP-0022 2.1 |
| L1.collections | M | D | Catalog | each collection named without a verb is `OPERATION_REQUIRED` with `expected` its operations in tree order and `meta.operation` the collection (not on HTTP, where the method is the verb) | ATIP-0018 1.2, ATIP-0001 1.5 |
| L1.answers | M | D | Steps | every answer keeps the rules of `envelope_problems` that need the catalog and no other check owns: `meta.tool` and `meta.toolVersion` against the catalog's, `expected` only where allowed, hint shape, no step with `missing` in `next`, every step resolves and validates against `Input` | ATIP-0001 1.5; ATIP-0021 1.1, 2.1 |
| L1.error-field | M | D | Input | `error.field` names an argument to add on a constraint refusal, a declared argument the document lacks on `MISSING_ARGUMENT`, and `/operation` on `WRONG_TOOL` | ATIP-0023 1.1; ATIP-0024 1.1 |
| L1.output-data | M | D | Catalog | the `data` of a success validates against its operation's declared output | ATIP-0022 5.3 |
| L1.examples | M | D | Catalog | every example of a `read` operation runs without a refusal of the stateless checks | ATIP-0022 5.1 |
| L1.not-run | M | D | Catalog | each `notRun` operation answers an envelope as its first document; a write is run only with its `ok` request, else `unprovided` | ATIP-0009 1.4, ATIP-0022 5.1 |
| L1.input-unknown | M | D | Input | a key that is no argument is `INPUT_INVALID` at its pointer; on HTTP not for a `delete`, whose request cannot carry it | ATIP-0024 1.1 |
| L1.input-type | M | D | Input | a value of another JSON type is refused at its pointer | ATIP-0019 1.1, ATIP-0024 1.1 |
| L1.input-missing | M | D | Input | each required argument left out is refused at its pointer | ATIP-0024 1.1 |
| L1.domains | M | D | Input | each value just outside a domain (and each `domainRejects`) is refused at its pointer; the bounds are accepted | ATIP-0024 1.1; ATIP-0020 |
| L1.numbers | M | D | Input | each integer argument given an integer outside ±(2^53−1) (`2^53`, `-2^53`, `2^53 + 1`) is refused at its pointer, never rounded into range | ATIP-0019 2 |
| L1.constraints | M | D | Input | a request breaking one constraint alone is refused with its code at one of its arguments; else `entailed`. No answer of the run refuses with `INPUT_INVALID` `CONSTRAINT` for an operation that declares no `constraints`, but at `/commit` or `/planDigest` of a `destructive` one | ATIP-0023 1.1 |
| L1.validators | M | D | Input | every `rejects` document of every validator, in the state before `setup`, is refused with its code | ATIP-0023 1.1, ATIP-0024 1.1 |
| L1.check-order | M | D | Input | an unknown argument is refused the same before `setup` as in the fixture state | ATIP-0024 1.1 |
| L1.steps | M | D | Steps | every `next` step of a `read` the run saw runs through the driver without a stateless refusal | ATIP-0021 1.1 |
| L1.paging | M | D | Paging, fields | `limit: 1` gives one item and a next-page step to the next; the cursor with other arguments is `CURSOR_INVALID` at `/cursor` | ATIP-0028 1 |
| L1.fields | M | D | Paging, fields | a selection keeps its paths and the `keep` paths, `meta.fields` says so, an unknown path is refused at `/fields` | ATIP-0030; ATIP-0029 1 |
| L1.help-line | M | I | CLI only | the first line of the root `--help` names `<tool> schema --json` | ATIP-0035 1.3 |
| L1.help-length | M (S for a tool that declares 2.0) | I | CLI only | the root `--help` prints at most 10,000 code points | ATIP-0035 1.5 |
| L1.help-json | M | I | CLI only | `--help --json` and `--version --json` are `INPUT_INVALID` at `""`; `--help` hints at `schema` for the node | ATIP-0035 1.2 |
| L1.flag-form | M | D | CLI only | every request answers the same in its T9 form and its flag and operand form | ATIP-0034 1.1, 4 |
| L1.input-conflict | M | D | CLI only | an argument on argv and in `--input` with different values is `INPUT_CONFLICT` at its pointer; the same value merges. Every compared request with a string or number argument is sent the two values. The one value is sent for one argument of each value type: of a `read` request where one has the type, else of another that changes nothing (a preview, or with `dryRun`), the smallest operation id first; where no request changes nothing, of the write with the smallest id | ATIP-0034 3.2 |
| L1.control-in-document | M | D | CLI only | a control argument inside `--input` is `INPUT_INVALID`, reason `CONTROL_IN_DOCUMENT` | ATIP-0019 4.2; ATIP-0034 3.1 |
| L1.input-framing | M | D | CLI only | each framing failure of `--input` is refused at `""` with its code and reserved reason; `--input` without a value is `SYNTAX`. Sent to one covered operation for each pair of `input.batch` and `input.maxBytes`: a `read` one where one declares the pair, else another, the smallest id first | ATIP-0033 2.4; ATIP-0034 1, 2 |
| L1.input-env | M | D | CLI only | each declared `cli.env` variable fills an absent argument (when omitting it breaks no constraint) and neither overrides nor conflicts with an explicitly given argument | ATIP-0034 3.2 |
| L1.input-dash-values | M | D | CLI only | dash-leading and brace-leading string values (`-x`, `--help`, `{not-a-file`) inside `--input` and joined flag form are read as string data, never as options, `--help`, or `--input` framing failures | ATIP-0034 1.2, 2.1 |
| L1.argv-grammar | M | D | CLI only | every compared request answers the same with its values joined and separate, and with its operands after `--`; every switch of every read operation given twice answers as once; every comma list of every covered request that a value is known for answers the same split and repeated, an empty piece refused. The two forms are sent where they change nothing (with `dryRun` for a write that declares it); another write is sent the empty piece alone, unless no comma list is on a request that changes nothing: then the write with the smallest id is sent all three | ATIP-0033 2, 3.2 |
| L1.malformed-argv | M | D | CLI only | each malformed form of argv (a value missing, a value on a switch, a valued option repeated, an element that is no option, an operand too many) is refused with `SYNTAX` at `""`, exit 2. Of the `read` operations, smallest id first: a value on `--json`, an element that is no option and an operand too many go to one operation for each operand shape (the number of positions, the last variadic or not); a value missing to one option of each value type, repeatable or not; an option repeated to one of each value type that is not repeatable; a value on a declared switch to one switch of each kind (boolean, count) | ATIP-0033 2.4 |
| L1.argv-order | M | D | CLI only | of several faults the first in the fixed order is the answer: no operation named, then an undeclared option, before a missing argument, an extra operand or an unreadable `--input`. Of the `read` operations, smallest id first: the `--input` file and the extra operand go to one operation for each operand shape, the missing argument to one for each kind of required argument (operand or option, and value type) | ATIP-0033 2.5 |
| L1.http-request | M | I | HTTP only | `QUERY /{surface}/schema` with an empty body or an empty chunked body of `application/json`, and with `application/json; charset=utf-8`, answers the tree its `GET` answers | ATIP-0037 2.1, 3.3 |
| L1.mcp-discover | M | I | MCP only | the result of `server/discover` has the `tools` capability, and the first line of its `instructions` names `read` with `{"operation":"schema"}` | ATIP-0040 3.1, ATIP-0012 3.1 |
| L1.mcp-resolution | M | D | MCP only | a missing `operation` is `MISSING_ARGUMENT` and a number `INVALID_VALUE` at `/operation`; every operation through either other tool is `WRONG_TOOL` at `/operation`, `meta.operation` the operation, the hint the step of the operation alone naming the right tool, with no arguments; `arguments` `[]`, `"x"` and `null` are `NOT_OBJECT` at `/arguments` without `received`, an omitted one is `{}`; `arguments` longer than `input.maxBytes`, an object or a string, is `INPUT_TOO_LARGE` at `""`; two faults are answered for the earlier step of ATIP-0039 1.1 (the tool name, the operation, the effect, then `arguments`) | ATIP-0039 1.1, ATIP-0040 1.4, ATIP-0039 2.1; ATIP-0024 1.1, ATIP-0019 6.1 |
| L1.idempotency | M | D | Idempotency | a repeated `ok` write: `replay-safe` and `content-keyed` change nothing more, `once` is refused | ATIP-0008 3.1 |
| L1.parity-catalog | M | I | Parity | the operation documents both catalogs hold are equal once the removals of ATIP-0025 2.1 are made, apart from `examples` of `schema` | ATIP-0025 1.1, 2.1 |
| L1.parity-answers | M | D | Parity | each request the fixture lists to succeed answers the same envelope on both bindings, apart from what varies between two runs | ATIP-0025 1.1 |
| L1.http-openapi | M | D | HTTP only | `GET {base}/{surface}/openapi.json` (with or without a query string) is `200`, `application/json`, and equals `atip::catalog::Catalog::openapi` of the catalog the `schema` answers make; `HEAD` answers the same status and headers with no body | ATIP-0052 1.1, 1.2 |
| L1.generator-schemas | S | D | HTTP only | the schemas of the operations the catalog holds have no `not`, `patternProperties`, `propertyNames` inside a union, `type` array of several types or `enum` of objects or arrays: each one is an advisory naming the operation and the JSON Pointer of the keyword in its `schemas` answer (`atip::check::generator_advisories`) | ATIP-0052 1.1 item 5 |
| L1.search | S | D | Guide | each fixture query ranks its expected operation among the first five | ATIP-0026 1.1 |

### L2

| Id | | Mode | Group | Pass when | Rules |
|---|---|---|---|---|---|
| L2.help-guide | M | I | CLI only | the first line of `--help` also names `<tool> skills list` and `<tool> skills get <ID>` | ATIP-0035 1.3 |
| L2.destructive-preview | M | D | Destructive | a preview answers its plan and changes nothing; with `planMemory` it writes under its `directory` alone, its commit step may leave `planDigest` out, and on the CLI the step of a preview for a named party does; over MCP such a preview may answer no `data.planDigest` either (ATIP-0041 1.7) | ATIP-0041 1.1 |
| L2.destructive-stale | M | D | Destructive | the commit step with a digest changed by one character is `PLAN_STALE`, leading with the preview; with `planMemory`, on the CLI, a commit without the digest of a plan another party has since changed is `PLAN_STALE` at `/commit` | ATIP-0041 1.3 |
| L2.destructive-half | M | D | Destructive | half a commit (`commit` without `planDigest`, or the reverse) is refused; with `planMemory`, on the CLI, a commit without the digest is refused before any preview, after another party's, with no party named, and a second time on one preview | ATIP-0041 1.3 |
| L2.destructive-commit | M | D | Destructive | the commit step commits and its effects happen: files change, or the same preview after it answers another plan (where an MCP server shows no digest and neither can be seen, or the plan stays the same and the commit's data names what it made, the commit is taken at its word); with `planMemory`, on the CLI, the party of a preview commits without the digest | ATIP-0041 1.3 |
| L2.dry-run | M | D | Destructive | `dryRun: true` succeeds and changes nothing | ATIP-0042 1 |
| L2.dry-run-key | M | D | Idempotency | for an operation that takes `dryRun` and `idempotencyKey`: the write under the key of a dry run does its work, and a dry run under the key of that write is not `IDEMPOTENCY_KEY_CONFLICT` | ATIP-0043 1 |
| L2.destructive-key | M | D | Idempotency | for a `destructive` operation that takes `idempotencyKey`: a commit with a key commits after a preview without one and after a preview with the same one; the commit repeated with its key answers the first answer, but for an optional member that holds a string of `format: "password"`; a commit of another plan under its key is `IDEMPOTENCY_KEY_CONFLICT`; a preview under the key of a commit is not; two commits of one plan with one fresh key at once answer one commit; after a commit refused for a stale digest, the commit with the right digest under the same key commits | ATIP-0043 1; ATIP-0041 1.2 |
| L2.idempotency-key | M | D | Idempotency | for an operation that is not `destructive`: a repeated key answers the first answer, but for an optional member that holds a string of `format: "password"`; a concurrent pair answers one result; another payload is `IDEMPOTENCY_KEY_CONFLICT`: the first other `ok` request of the fixture, else the first the checker makes that the operation does not refuse the same under a key of its own, and a note when there is none. On the CLI, for one that also takes a batch: each `keyedBatches` entry sent again reports every item with the `status` and `data` of its first run, but for such a member, and makes no new effect | ATIP-0043 1; ATIP-0047 2.5 |
| L2.work | M | D | Work | accepted work leads with its monitor; driven to `done`, `failed` and the time limit, each ends as the core says; an unknown work id is a `NOT_FOUND` code, of the form of a real one where the tool refuses another form as input | ATIP-0044 1 |
| L2.stream | M | D | Stream | start, events and end by `atip::check::stream_problems` (on MCP the `end` line's envelope); a refusal before the stream is one plain envelope | ATIP-0045 1, 1.1; ATIP-0048 1; ATIP-0054 1.1 |
| L2.stream-resume | M | D | Stream | for a stream operation that declares `cursor`, with its first `ok` request: a `cursor` the tool never gave is refused with `CURSOR_INVALID` and no stream item; the `id` of the second event, sent as `cursor`, goes on with the third. On MCP, whose events carry no `id`, the stream goes on from the `meta.page.nextCursor` of the request with `limit: 2` | ATIP-0045 1.4 |
| L2.batch | M | D | CLI only | an all-`ok` batch succeeds; a stateless failure is refused at `/<index>/…` with no `data`; a batch whose last element is not an object is `NOT_OBJECT` at `/<index>` of that element; a stop is `BATCH_INCOMPLETE` with statuses | ATIP-0047 1.2, 2 |
| L2.skills | M | D | Guide | `skills.list` answers without state and changes nothing; `skills.get` answers each guide it lists; an unknown id is refused at `/id` with `expected` | ATIP-0046 1; ATIP-0035 3 |
| L2.guide-commands | M | D | Guide | every fenced step line of a guide (`{"operation", "arguments"}`) validates against its operation's `Input`; on the CLI, every fenced line that starts with the tool name parses as a request of the catalog | ATIP-0046 1.2; ATIP-0035 3 |
| L2.http-accepted | M | D | HTTP only | a success of an operation with `async` is `202`, with `Location` naming the monitor's `GET` route when the monitor step renders to a `GET` | ATIP-0051 1.1 |
| L2.mcp-progress | M | D | MCP only | a stream operation called with a `progressToken` sends one `notifications/progress` per event with that token, `progress` 1, 2, … and `message` the event's data as compact JSON; no call without a token gets one | ATIP-0054 1.2 |
| L2.mcp-tasks | M | D | MCP only | when an operation has `async`, `server/discover` declares `io.modelcontextprotocol/tasks`; a client declaring it gets a `CreateTaskResult` (`resultType: "task"`, `status: "working"`) for accepted work and a `complete` result for a refusal before it; `tasks/get` drives the task to `"completed"` (with `isError` matching the outcome) or leaves it `"working"`, `tasks/cancel` acknowledges, and `subscriptions/listen` acknowledges and closes gracefully; an unknown `taskId` is `-32602`, and a task method without the capability is `-32021`; no work id is reported under two monitors (ATIP-0055 2.2) | ATIP-0055 1.1, 2, 3.1 |
| L2.mcp-skills | M | D | MCP only | the guides of `skills.list` and `skills.get` are also served through `io.modelcontextprotocol/skills` and `resources`: `server/discover` declares both and the first line of its `instructions` also names `skills.list` and `skills.get`; `skills/list` and `skills/get` match the `SKILL.md` files served by `resources/read`, `resources/list` lists them and `resources/templates/list` lists none; an unknown skill or resource is `-32602` | ATIP-0053 1, 2.1; ATIP-0040 3.1 |
| L2.http-sse | M | D | HTTP only | an event stream is `200` for an operation with a stream output and never a refusal; each event one `event:` naming the line's `type` and one `data:` line, no other field, ended by a blank line | ATIP-0050 1.1, 1.2 |

### Against §6.2 of the proposal

Every row of `proposals/atip-2.md` §6.2 has an owner above. On MCP, "`isError` against `ok`" is `L0.outcome`'s, the
binding's outcome signal as the status is on HTTP.

## 7. Details

### 7.1 Invocations in guides

A guide writes its examples in the CLI syntax when the tool serves the CLI binding, and as steps when it does not (ATIP-0046 1.2). A fenced line that is a JSON object is a step: its operation must be one of the catalog and its arguments must
validate against the operation's `Input` and constraints, on every binding; an argument whose value is a
`<PLACEHOLDER>` is left out and not required, as a hint's `missing` argument is. A fenced line that starts with the
tool name is split into words by `atip::check::parse_argv` and read as a request of the catalog by the CLI grammar, a
`<PLACEHOLDER>` replaced by a value first; a line with a shell operator outside quotes is not a command line and is
skipped. That reading needs the CLI catalog, so a run on another binding notes the command lines and leaves them to the
run on the CLI.

### 7.2 Seeded-violation tests

A check that never fails proves nothing, so every check is tested against a seeded violation of its rule. The
checker's test suite has a **fake tool** (`crates/atip-check/fake-tool/`), an `atip/2` tool built on the crate `atip`
whose catalog has every feature the checks need: paging, field selection, a destructive operation, accepted work under
two monitors, a stream a caller can resume, a batch whose elements carry keys, a check over a scope that can hold
nothing, a server that does not end, a guide. `fake serve` serves the same operations over HTTP with the crate's
`atip::http`, the credential `Bearer fake-token` and `schema`, `skills.list` and `skills.get` open; with `FAKE_MCP` set
every check of L2 on the three
bindings and the parity checks of its CLI with each server binding. A seed is a name in the file `<binary>.seeds` next
to the binary; the test `seeds` copies the fake once per seed and asserts that the deep L2 run fails exactly the seed's
check and every other MUST check passes or is `unsupported`. Every check has at least one seed: the core and CLI checks
on the CLI, the HTTP checks (and `L0.outcome` read from the status) on HTTP, the MCP checks (and `L0.outcome` read from
`isError`) on MCP, and the parity checks on the CLI with MCP; a sample of the core seeds runs on HTTP and on MCP too.
`L0.help-schema`'s seed shows only on a tool without a tree, so it is judged at L0 beside the seed that removes the tree.
`crates/atip-check/tests/seeds.rs` lists them. Examples:

| Seed | Check that must fail |
|---|---|
| `nullHint`: a `hint` of `null` | L0.no-null |
| `refusalExit1`: a refusal exits 1 | L0.outcome |
| `extraNewline`: a blank line after the document | L0.one-document |
| `ciSwitch`: `CI=1` switches the probe to text | L0.no-env-switch |
| `schemaWrites`: `schema` writes a cache file | L1.no-state |
| `unknownCodeNotFound`: an unknown error code is `OPERATION_NOT_FOUND` | L1.schema-answers |
| `exampleRefused`: an example is refused as invalid input | L1.examples |
| `halfCommits`: `commit` without `planDigest` commits | L2.destructive-half |
| `streamNoEnd`: the stream stops without `end` | L2.stream |
| `readWrites`: a successful read writes a file its fixture does not allow | L0.effects |
| `httpBodyBeforeLength`: the server reads the body before it holds `Content-Length` against `input.maxBytes` | L0.http-too-large |
| `httpOrderSwapped`: the query string is judged before the media type | L0.http-order |
| `generatorNot`: a member of `Item` has a schema that uses `not` | L1.generator-schemas (an advisory) |
| `mcpWrongToolRuns`: an operation called through the tool of another effect runs | L1.mcp-resolution |
| `mcpProgressWithoutToken`: stream events are sent as progress without a token | L2.mcp-progress |
| `mcpAnyVersion`: a request of another MCP revision is answered as one of `2026-07-28` | L0.mcp-revision |
| `mcpTaskUnknownInternal`: `tasks/get` of an unknown `taskId` answers `-32603` instead of `-32602` | L2.mcp-tasks |
| `mcpSkillDigestStale`: `skills/list` reports a digest that does not match `SKILL.md` | L2.mcp-skills |
| `parityAnswerDiffers`: the MCP binding answers `items.get` with another size | L1.parity-answers |
| `emptyScopeOk`: a check of an empty scope succeeds | L0.unverifiable |
| `stepSecret`: a `next` step carries a credential as an argument | L0.step-secrets |
| `helpNamesSchema`: a tool without a tree names `schema --json` in `--help` | L0.help-schema |
| `streamResumeRepeats`: a resumed stream repeats the event it was given | L2.stream-resume |
| `batchKeyIgnored`: the key of a batch element is not looked up | L2.idempotency-key |
| `httpQueryLinkNext`: a `QUERY` answer carries `Link: rel="next"` | L1.http-method |
| `warningMeaningDiffers`: a warning takes an error code's name for another meaning | L1.catalog |
| `undeclaredConstraint`: an operation without `constraints` refuses with `CONSTRAINT` | L1.constraints |
| `mcpTreePartial`: an MCP tree leaves out only some entries of a collection | L1.schema-answers |
| `treeShort`: a tree on the CLI or HTTP leaves out the entries of collections | L1.schema-answers |
| `mcpTreeRootLeftOut`: an MCP tree leaves out a root operation | L1.mcp-tools-list, L1.unknown-operation |
| `keyConflictAsInput`: a repeat of a key with another payload is refused as if an argument were wrong | L2.idempotency-key |
| `workIdShared`: two monitors report one work id | L2.mcp-tasks |
| `unsafeIntegerAccepted`: `items.create` accepts `size` outside ±(2^53−1) | L1.numbers |
| `envOverridesExplicit`: `FAKE_TAG` overrides an explicit `tag` | L1.input-env |
| `envIgnored`: `FAKE_TAG` does not fill an omitted `tag` | L1.input-env |
| `dashValueAsFlag`: `-x`, `--help` or `{not-a-file` in `tag` is refused as syntax | L1.input-dash-values |

## 8. What the tool's own tests must cover

A green checker run does not prove these. They are part of conformance, and the checker cannot see them, so the tool's
own tests must cover them and its CI must show the evidence:

| Obligation | Why the checker cannot | Evidence |
|---|---|---|
| The catalog is complete: every parser node is an operation or a collection of `schema` | the checker sees only what `schema` lists | `Table::project` refusing a shape it cannot express, or a parser/catalog parity test |
| Every emitted code and reason is registered | unreached paths are invisible | typed construction (`atip::Error::new(&row, …)`) or a source scan |
| Constraints and validators of writes beyond the fixture | the checker runs only listed requests | unit tests per validator predicate and per constraint |
| A preview's `effects` are complete and a commit does exactly them | the checker sees files, not remote state | tool tests against fake stores |
| Remote effects of reads and refusals | outside the snapshot | tests with fake backends asserting no calls |
| Secrets never appear in errors, `next` or reports | the checker has no secrets to look for: `L0.step-secrets` sees only what the name or the form of a step's argument shows | tests that inject a known secret and grep all outputs |
| Commit atomicity against concurrent changes | needs controlled interleaving | tool tests |
| Idempotency keys: atomic reservation, a crash between the remote effect and recording it, retention expiry | needs fault injection and a controllable clock | tool tests against a fake backend |
| A stream cut off mid-way leaves no half-applied state | the checker can only kill the process | tests that kill the stream writer between events |
| No prompt reads the terminal through `/dev/tty` | the checker's pseudo-terminal is not the controlling terminal | a test or source scan showing the tool never opens `/dev/tty` |
| A stop after a step made effects is reported with the tool's `<SUBJECT>_INCOMPLETE` code and the refused code as `reason` | the checker cannot stop an operation between two of its steps | a test per such operation |
| Warning codes are registered | warnings no run raises are invisible | typed construction of warnings or a scan of `meta.warnings` call sites |
