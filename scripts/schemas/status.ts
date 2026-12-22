// spec/status.schema.json: the status document of a repository (scripts/status.ts).
import { Schema } from "effect"
import { count, matching, patternKey, positive, text } from "../../packages/atip/src/wire/checks.ts"

export const id = "https://github.com/journeyWorker/atip/spec/status.schema.json"

/** An object that also takes any `x-` member, the extension of one repository. */
const extended = <const F extends Schema.Struct.Fields>(fields: F) =>
  Schema.StructWithRest(Schema.Struct(fields), [Schema.Record(patternKey(/^x-/u), Schema.Unknown.annotate({ description: "An extension member of one repository." }))])

const digest = Schema.toType(matching(/^[0-9a-f]{64}$/u).annotate({ description: "A sha256 as 64 lower-case hex digits." }))

const countDef = Schema.toType(count().annotate({ description: "A count." }))

const stage = Schema.toType(Schema.Literals(["proposed", "specced", "building", "verifying", "shipped"]).annotate({ description: "The stage of a subject in canon, earliest first." }))

const state = Schema.toType(
  Schema.Union([Schema.Literals(["failed", "uncovered", "passed"]), Schema.Null]).annotate({
    description:
      "The run state of a row, in canon's words: `failed` its last verification failed or its subject diverges or is blocked, `uncovered` nothing verifies it or its subject's scenarios lack evidence, `passed` its last verification passed; null when the row has none. Whether an app reaches the row is `reachable`, not a state.",
  }),
)

const canon = Schema.toType(
  extended({
    version: text().annotateKey({ description: "The canon version that printed the values." }),
    statusVersion: positive.annotateKey({ description: "The `statusVersion` of `canon status --json` that was read." }),
    inputsDigest: digest.annotateKey({
      description:
        "The sha256 of the sorted lines `<sha256 of the file>  <path>` over the inputs of this section that a checker cannot recompute: the files the canon command reads. Each repository's generator prints its own list; the default is `canon.yaml` and every file under `.canon/` that `git ls-files --cached --others --exclude-standard` lists, except `.canon/archive/` and `.canon/artifacts/`. A checker without canon recomputes the digest over its own list and compares, so a stale section is seen.",
    }),
    subjects: Schema.Array(
      Schema.Struct({
        id: text().annotateKey({ description: "The subject's id." }),
        status: stage.annotateKey({ description: "The subject's stage." }),
        scenarios: countDef.annotateKey({ description: "How many scenarios the subject has." }),
        evidenced: countDef.annotateKey({ description: "How many of them have evidence." }),
        reviewed: countDef.annotateKey({ description: "How many of them are reviewed." }),
        divergent: countDef.annotateKey({ description: "How many scenarios diverge from their evidence." }),
        openBlockers: countDef.annotateKey({ description: "How many blockers are open." }),
        changes: Schema.Array(
          Schema.Struct({
            change: text().annotateKey({ description: "The change's id." }),
            brief: Schema.Union([Schema.String, Schema.Null]).annotateKey({ description: "The brief's path, null when the file does not exist." }),
            ticket: Schema.Union([positive, Schema.Null]).annotateKey({ description: "The number of the decision ticket that approved the brief, null when none did." }),
            approvedAt: Schema.Union([Schema.String, Schema.Null]).annotateKey({ description: "The time of the approval line of the brief, null when there is none." }),
          }),
        ).annotateKey({ description: "The changes of the subject in the order canon lists them." }),
      }),
    ).annotateKey({ description: "The subjects of canon status, sorted by id." }),
    scenarios: Schema.Record(Schema.String, text().annotate({ description: "The subject's id." })).annotateKey({ description: "Scenario id to the id of its subject." }),
    reviewedScenarios: Schema.Array(text().annotate({ description: "A scenario id." })).annotateKey({ description: "The ids of the scenarios that a review record names, sorted." }),
  }).annotate({ description: "What only the canon command knows. Written on a desktop, read everywhere." }),
)

const row = Schema.toType(
  extended({
    kind: text().annotateKey({ description: "What the row is: atip writes `spec` and `package`; another repository names its own kinds." }),
    id: text().annotateKey({ description: "The row's id, which is unique in the document." }),
    title: Schema.String.annotateKey({ description: "The row's title." }),
    status: state.annotateKey({ description: "The row's run state, null when it has none." }),
    level: Schema.optionalKey(Schema.Literals(["L0", "L1", "L2"])).annotateKey({ description: "The level of the row, for a repository that grades its rows." }),
    requirement: Schema.optionalKey(Schema.String).annotateKey({ description: "Whether the row is required, as the row's source says." }),
    revision: Schema.optionalKey(Schema.String).annotateKey({ description: "The revision of the row's source." }),
    part: Schema.optionalKey(Schema.String).annotateKey({ description: "The part of a larger whole that the row belongs to." }),
    open: Schema.optionalKey(Schema.Array(text().annotate({ description: "An open question's number." }))).annotateKey({ description: "The numbers of the open questions that touch the row." }),
    ruledBy: Schema.optionalKey(Schema.Array(text().annotate({ description: "A decision's number." }))).annotateKey({ description: "The decisions that rule the row." }),
    usedEvidence: Schema.optionalKey(Schema.Union([Schema.Literals(["workspace-dependency", "call-log", "row-count", "deploy"]), matching(/^x-/u), Schema.Null])).annotateKey({
      description:
        "How the row was seen to be used: `workspace-dependency` an app reaches it through workspace dependencies, `call-log` a record of calls, `row-count` the rows of a table, `deploy` a record of deployment; a value starting with `x-` is a method of one repository; null when nothing shows its use or the row is a root.",
    }),
    reachable: Schema.optionalKey(Schema.Boolean).annotateKey({
      description:
        "Whether the repository's own code reaches a package row: true when an app reaches it through workspace dependencies or when it is a root (an app or a tool), false when nothing does. Optional: a collector that cannot tell leaves it out.",
    }),
    file: Schema.optionalKey(text()).annotateKey({ description: "A spec row's file name inside the home." }),
    binds: Schema.optionalKey(Schema.Array(Schema.String.annotate({ description: "A party the spec binds." }))).annotateKey({ description: "The parties a spec row binds." }),
    specStatus: Schema.optionalKey(Schema.String).annotateKey({
      description: "The status of the spec header of a spec row, as the header writes it. The vocabulary is the header's, so the schema does not close it.",
    }),
    stability: Schema.optionalKey(
      Schema.Struct({
        alpha: countDef.annotateKey({ description: "Shapes at alpha." }),
        beta: countDef.annotateKey({ description: "Shapes at beta." }),
        stable: countDef.annotateKey({ description: "Shapes at stable." }),
      }),
    ).annotateKey({ description: "How many shapes of a spec row are at each stability." }),
    registry: Schema.optionalKey(
      Schema.Struct({
        active: countDef.annotateKey({ description: "Active rows." }),
        reserved: countDef.annotateKey({ description: "Reserved rows." }),
      }),
    ).annotateKey({ description: "How many registry rows a spec row owns, by state." }),
    packages: Schema.optionalKey(Schema.Array(text().annotate({ description: "A package's path." }))).annotateKey({ description: "The packages that declare a spec row." }),
    declares: Schema.optionalKey(Schema.Array(text().annotate({ description: "A spec id." }))).annotateKey({ description: "The specs a package row's source implements." }),
    hasTests: Schema.optionalKey(Schema.Boolean).annotateKey({ description: "Whether a package row has a test script." }),
    stage: Schema.optionalKey(Schema.Union([Schema.Literals(["proposed", "specced", "building", "verifying", "shipped"]), Schema.Null])).annotateKey({
      description: "The earliest stage of the subjects a package row's junit file names, null when it names none.",
    }),
    scenarios: Schema.optionalKey(
      Schema.Struct({
        found: countDef.annotateKey({ description: "Distinct scenario ids found in the file." }),
        reviewed: countDef.annotateKey({ description: "How many of them have a review record." }),
      }),
    ).annotateKey({ description: "The scenarios a package row's own junit file names." }),
    tests: Schema.optionalKey(
      Schema.Union([
        Schema.Struct({
          testcases: countDef.annotateKey({ description: "Testcases." }),
          failures: countDef.annotateKey({ description: "Failures." }),
          errors: countDef.annotateKey({ description: "Errors." }),
        }),
        Schema.Null,
      ]),
    ).annotateKey({ description: "The counts of a package row's junit file, null without one." }),
    evidenceChange: Schema.optionalKey(Schema.Union([Schema.String, Schema.Null])).annotateKey({ description: "The change whose junit file was read, null without one." }),
    subjects: Schema.optionalKey(
      Schema.Array(
        Schema.Struct({
          id: text().annotateKey({ description: "The subject's id." }),
          stage: stage.annotateKey({ description: "The subject's stage." }),
          scenarios: countDef.annotateKey({ description: "The subject's scenarios, whatever package runs them." }),
          evidenced: countDef.annotateKey({ description: "The subject's evidenced scenarios." }),
          reviewed: countDef.annotateKey({ description: "The subject's reviewed scenarios." }),
          brief: Schema.Union([Schema.String, Schema.Null]).annotateKey({ description: "The brief of the subject's last change, null without a file." }),
        }),
      ),
    ).annotateKey({ description: "The subjects a package row's junit file names, with their own totals." }),
    ticket: Schema.optionalKey(Schema.Union([positive, Schema.Null])).annotateKey({ description: "The number of the last decision ticket of the subjects, null when none." }),
  }).annotate({ description: "One row of a layer. Only the members every repository shares are required; a collector fills the members of its own kinds and its own tests assert them." }),
)

const layer = Schema.toType(
  extended({
    id: text().annotateKey({ description: "The layer's id." }),
    title: text().annotateKey({ description: "The layer's heading." }),
    denominators: Schema.Array(
      Schema.Struct({
        label: text().annotateKey({ description: "What is counted, which is the column's name." }),
        num: countDef.annotateKey({ description: "How many rows have it." }),
        den: countDef.annotateKey({ description: "Out of how many rows." }),
        group: Schema.optionalKey(text()).annotateKey({ description: "What kind of row the item counts when one label counts two kinds, such as spec rows and package rows." }),
      }),
    ).annotateKey({ description: "The counts of the layer, in the order the summary table shows them as columns. Items with one label share a column." }),
    rows: Schema.Array(row).annotateKey({ description: "The layer's rows." }),
  }).annotate({ description: "A group of rows under one heading, with the counts the summary table shows." }),
)

const openRow = Schema.toType(
  extended({
    id: text().annotateKey({ description: "The question's number." }),
    question: Schema.String.annotateKey({ description: "The question's text." }),
    answer: Schema.String.annotateKey({ description: "How the question gets answered." }),
    waitsOn: text().annotateKey({ description: "Who the question waits on: operator, owner, another owner or none, optionally followed by `#` and a reference." }),
    touches: Schema.Array(text().annotate({ description: "A row id." })).annotateKey({ description: "The ids of the rows the question touches, without repeats." }),
  }).annotate({ description: "An open question." }),
)

const repository = Schema.toType(
  extended({
    layers: Schema.Array(layer).annotateKey({ description: "The layers of the page, in the order the page shows them." }),
    open: Schema.Array(openRow).annotateKey({ description: "The open questions." }),
  }).annotate({ description: "What every machine recomputes from the repository's files and the canon section." }),
)

export const root = Schema.toType(
  extended({
    $schema: Schema.optionalKey(Schema.Literal("status.schema.json")).annotateKey({ description: "The schema of the document, relative to it: `status.schema.json`." }),
    schemaVersion: Schema.Literal(3).annotateKey({
      description:
        "The version of this schema. A reader refuses a document with another version. It goes up only when a document valid under the old schema becomes invalid or a member changes its meaning; adding an optional member or changing a description leaves it.",
    }),
    generatedBy: Schema.optionalKey(
      Schema.Struct({
        name: text().annotateKey({ description: "The collector's name." }),
        version: text().annotateKey({ description: "The collector's own version, not the schema's." }),
      }),
    ).annotateKey({ description: "The collector that wrote the document." }),
    sourceCommit: Schema.optionalKey(matching(/^[0-9a-f]{7,64}$/u)).annotateKey({
      description: "The commit the inputs were last changed in. A repository whose inputs are committed together with the document cannot fill it.",
    }),
    changedSince: Schema.optionalKey(Schema.Array(text().annotate({ description: "The id of a row." }))).annotateKey({
      description: "The ids of the rows that changed since a revision the collector names. A collector that leaves the change to `git diff` omits it.",
    }),
    readingGuide: Schema.optionalKey(Schema.Array(Schema.String.annotate({ description: "One line of the reading section, markdown." }))).annotateKey({
      description: "The lines of the page's reading section. The renderer prints them as they are, so each repository states its own rules.",
    }),
    canon: canon.annotateKey({ description: "What only the canon command knows: subjects, scenarios and reviews. Written on a desktop, read everywhere." }),
    repository: repository.annotateKey({ description: "What every machine recomputes from the repository's files and the canon section: the layers with their rows, and the open questions." }),
  }).annotate({
    title: "The status of a repository: spec/status.json, the input of the page spec/STATUS.md",
    description:
      "atip's schema of its status document. A collector writes the document, a renderer turns it into a page and a checker recomputes it. `canon` holds what only the canon command knows, with the digest of the inputs that section was made from. `repository` holds what every machine recomputes from the files of the repository and the `canon` section. A member whose name starts with `x-` is the extension of one repository: the schema and the renderers of the others ignore it. The schema asks only for what every repository shares; a collector keeps its own rows richer and its own tests check them. The `schemaVersion` goes up only when a document that was valid under the old schema stops being valid or a member changes its meaning; an optional member or a description does not raise it, so a reader of the old version stays right.",
  }),
)

export const defs = { digest, count: countDef, stage, state, canon, repository, layer, openRow, row }
