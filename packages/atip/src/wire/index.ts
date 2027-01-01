/**
 * The atip/2 wire shapes, one per contract of schema/, declared in Effect Schema. A decoder of them rejects unknown
 * members only with `onExcessProperty: "error"`, which `wireProblems` passes: decode with it, or a closed object drops
 * what it does not name instead of refusing it, and a `oneOf` may then match twice.
 */
import { Result, Schema, SchemaIssue } from "effect";
import { pointer } from "../json.ts";
import * as batchReport from "./batch-report.ts";
import * as catalog from "./catalog.ts";
import * as cliInput from "./cli-input.ts";
import * as envelope from "./envelope.ts";
import * as error from "./error.ts";
import * as guide from "./guide.ts";
import * as registryEntry from "./registry-entry.ts";
import * as step from "./step.ts";
import * as streamLine from "./stream-line.ts";
import * as warningEntry from "./warning-entry.ts";

export { isValidStreamEventId, STREAM_EVENT_ID_PATTERN } from "./stream-line.ts";

/** The atip/2 wire shapes. */
export const Wire = {
  envelope: envelope.root,
  success: envelope.defs.success,
  failure: envelope.defs.failure,
  meta: envelope.defs.meta,
  work: envelope.defs.work,
  page: envelope.defs.page,
  truncated: envelope.defs.truncated,
  included: envelope.defs.included,
  warning: envelope.defs.warning,
  error: error.root,
  detail: error.defs.detail,
  hint: error.defs.hint,
  step: step.root,
  registryEntry: registryEntry.root,
  reasonEntry: registryEntry.defs.reason,
  warningEntry: warningEntry.root,
  schemaAnswer: catalog.root,
  catalogData: catalog.defs.data,
  tree: catalog.defs.tree,
  treeEntry: catalog.defs.treeEntry,
  collection: catalog.defs.collection,
  collectionSummary: catalog.defs.collectionSummary,
  treeGroup: catalog.defs.treeGroup,
  treeVerb: catalog.defs.treeVerb,
  operation: catalog.defs.operation,
  argument: catalog.defs.argument,
  output: catalog.defs.output,
  schemas: catalog.defs.schemas,
  errors: catalog.defs.errors,
  batchReport: batchReport.root,
  batchItem: batchReport.defs.item,
  streamLine: streamLine.root,
  start: streamLine.defs.start,
  event: streamLine.defs.event,
  end: streamLine.defs.end,
  guide: guide.root,
  cliInput: cliInput.root,
} as const;

/** envelope.schema.json: the success or failure envelope. */
export type Envelope = (typeof Wire.envelope)["Type"];
/** envelope.schema.json `success`. */
export type SuccessEnvelope = (typeof Wire.success)["Type"];
/** envelope.schema.json `failure`. */
export type FailureEnvelope = (typeof Wire.failure)["Type"];
/** envelope.schema.json `meta`. */
export type Meta = (typeof Wire.meta)["Type"];
/** envelope.schema.json `work`. */
export type Work = (typeof Wire.work)["Type"];
/** envelope.schema.json `page`. */
export type Page = (typeof Wire.page)["Type"];
/** envelope.schema.json `truncated`. */
export type Truncated = (typeof Wire.truncated)["Type"];
/** envelope.schema.json `included`. */
export type Included = (typeof Wire.included)["Type"];
/** envelope.schema.json `warning`. */
export type Warning = (typeof Wire.warning)["Type"];
/** error.schema.json: the `error` member of a failure envelope. */
export type ErrorObject = (typeof Wire.error)["Type"];
/** error.schema.json `detail`. */
export type ErrorDetail = (typeof Wire.detail)["Type"];
/** error.schema.json `hint`: `{text}` or a step. */
export type Hint = (typeof Wire.hint)["Type"];
/** step.schema.json: an operation id and its arguments. */
export type Step = (typeof Wire.step)["Type"];
/** registry-entry.schema.json: one row of the error registry. */
export type RegistryEntry = (typeof Wire.registryEntry)["Type"];
/** registry-entry.schema.json `reason`: one situation under a code. */
export type ReasonEntry = (typeof Wire.reasonEntry)["Type"];
/** warning-entry.schema.json: one row of the warning registry. */
export type WarningEntry = (typeof Wire.warningEntry)["Type"];
/** catalog.schema.json `data`: one of the eight documents of a `schema` answer. */
export type CatalogData = (typeof Wire.catalogData)["Type"];
/** catalog.schema.json `tree`. */
export type Tree = (typeof Wire.tree)["Type"];
/** catalog.schema.json `treeEntry`: an operation's entry of the tree or of a collection. */
export type TreeEntry = (typeof Wire.treeEntry)["Type"];
/** catalog.schema.json `collection`. */
export type CollectionDocument = (typeof Wire.collection)["Type"];
/** catalog.schema.json `collectionSummary`. */
export type CollectionSummary = (typeof Wire.collectionSummary)["Type"];
/** catalog.schema.json `treeGroup`. */
export type TreeGroup = (typeof Wire.treeGroup)["Type"];
/** catalog.schema.json `treeVerb`. */
export type TreeVerb = (typeof Wire.treeVerb)["Type"];
/** catalog.schema.json `operation`. */
export type OperationDocument = (typeof Wire.operation)["Type"];
/** catalog.schema.json `argument`. */
export type ArgumentObject = (typeof Wire.argument)["Type"];
/** catalog.schema.json `output`: a report, a stream or an artifact. */
export type Output = (typeof Wire.output)["Type"];
/** catalog.schema.json `schemas`. */
export type SchemasDocument = (typeof Wire.schemas)["Type"];
/** batch-report.schema.json: the data of a batch output. */
export type BatchReport = (typeof Wire.batchReport)["Type"];
/** batch-report.schema.json `item`. */
export type BatchItem = (typeof Wire.batchItem)["Type"];
/** stream-line.schema.json: a `start`, `event` or `end` line. */
export type StreamLine = (typeof Wire.streamLine)["Type"];
/** stream-line.schema.json `start`. */
export type StartLine = (typeof Wire.start)["Type"];
/** stream-line.schema.json `event`. */
export type EventLine = (typeof Wire.event)["Type"];
/** stream-line.schema.json `end`. */
export type EndLine = (typeof Wire.end)["Type"];
/** guide.schema.json: the data of `skills.get`. */
export type Guide = (typeof Wire.guide)["Type"];
/** cli-input.schema.json: one input document or a batch of them. */
export type CliInput = (typeof Wire.cliInput)["Type"];

const issuesOf = SchemaIssue.makeFormatterStandardSchemaV1();

/** The problems of `value` against a wire shape: empty when it passes, else one line per issue, `<RFC 6901 pointer, "/" for the document> <message>`. */
export const wireProblems = (
  schema: Schema.ConstraintDecoder<unknown>,
  value: unknown,
): ReadonlyArray<string> => {
  const result = Schema.decodeUnknownResult(schema, { errors: "all", onExcessProperty: "error" })(
    value,
  );
  if (Result.isSuccess(result)) return [];
  return issuesOf(result.failure.issue).issues.map(({ path = [], message }) => {
    const at = pointer(
      ...path.map((segment) => String(typeof segment === "object" ? segment.key : segment)),
    );
    return `${at === "" ? "/" : at} ${message}`;
  });
};
