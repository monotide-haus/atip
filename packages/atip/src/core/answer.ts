/**
 * The envelope of what an operation's code answered: projection, page step, accepted work (ATIP-0001 1, ATIP-0030, ATIP-0044 1).
 */
import type { Catalog, CatalogOperation } from "../catalog.ts";
import { conditionOf, type Step, ToolFailure } from "../codes.ts";
import {
  baseMeta,
  type Core,
  type Envelope,
  failureEnvelope,
  failureOf,
  outputsOf,
  schemaVersionOf,
  type Validated,
} from "../core.ts";
import { fieldsFailure, relationsOf } from "./check.ts";
import {
  type FieldsDeclaration,
  project,
  refName,
  type Selection,
  selectionPlan,
} from "../fields.ts";
import { isJsonObject, type Json, type JsonObject } from "../json.ts";
import { Answer, type AnswerExtras, type AnyOperation } from "../operation.ts";

/** The operations of a catalog that are a monitor, with the start operation's async declaration. */
const startOf = (catalog: Catalog, monitor: string): AnyOperation | undefined =>
  [...catalog.operations.values()].find(
    (operation) => operation.definition?.spec.async?.monitor === monitor,
  )?.definition;

/** The step that waits on accepted work (ATIP-0044 1.1): the monitor with the work's `id` and `wait`. */
const waitStep = (catalog: Catalog, monitor: string, id: string): Step => {
  const reason = startOf(catalog, monitor)?.spec.async?.reason ?? "wait for the work to end";
  return { operation: monitor, arguments: { id, wait: true }, reason };
};

/**
 * What the operation's code answered: its data, or a failure. `defect` marks a failure the code did not answer itself
 * (a throw, a die, an interruption), or may not answer (a code the operation does not declare, a returned `INTERNAL`):
 * what it had done by then is unknown.
 */
export type Outcome<D> =
  | { readonly kind: "data"; readonly value: D }
  | { readonly kind: "failure"; readonly failure: ToolFailure; readonly defect: boolean };

/** Whether a request makes no effect: a dry run (ATIP-0042 1), or a destructive operation's preview (ATIP-0041 1.1). */
export const changesNothing = (operation: CatalogOperation, validated: Validated): boolean => {
  const values = validated.values as Record<string, unknown>;
  return (
    values["dryRun"] === true ||
    (operation.definition?.spec.effect === "destructive" && values["commit"] !== true)
  );
};

/** `envelope` without the mark `successEnvelope` leaves for a batch report: what a single request is answered. */
export const published = (envelope: Envelope): Envelope => {
  if (envelope["unchanged"] !== true) return envelope;
  const { unchanged: _mark, ...sent } = envelope;
  return sent;
};

/**
 * The projection of an answer that follows `output` (ATIP-0030 6): by that output's declaration and its default, so an
 * answer of an output that declares no `fields` is not cut. A requested path that only another output selects is known
 * only now. A request that made no effect is refused as for any unknown path. After an effect a refusal would be untrue,
 * and cutting by the paths left would drop what was asked for: the answer stays whole, without `meta.fields`.
 */
const selectionOf = (
  operation: CatalogOperation,
  validated: Validated,
  output: JsonObject | undefined,
): { readonly records: string; readonly plan: Selection } | ToolFailure | undefined => {
  if (output === undefined || !isJsonObject(output["fields"])) return undefined;
  const fields = output["fields"] as unknown as FieldsDeclaration;
  const requested = validated.echo["fields"] as ReadonlyArray<string> | undefined;
  const unknown =
    requested === undefined ? undefined : fieldsFailure(operation, [output], requested);
  if (
    unknown !== undefined &&
    (operation.document["effect"] === "read" || changesNothing(operation, validated))
  )
    return unknown;
  // two scopes (ATIP-0032 2): the top level by `fields` or the default, each included relation by its own selection
  const relations = relationsOf(operation, validated.echo["include"]);
  const plan =
    unknown === undefined
      ? selectionPlan(fields, requested, relations)
      : selectionPlan(undefined, undefined, relations);
  // a relation the request does not include is absent from every record (ATIP-0032 2 rule 1), projected or not
  return plan.meta === undefined && plan.excluded.length === 0
    ? undefined
    : { records: fields.records, plan };
};

/** The success envelope of a handler's value (ATIP-0001 1): projection, page step, work and monitor steps. */
const successEnvelope = (
  catalog: Catalog,
  operation: CatalogOperation,
  validated: Validated,
  result: unknown,
): Envelope | ToolFailure => {
  const id = operation.document["operation"] as string;
  const definition = operation.definition;
  const answer = result instanceof Answer ? result : new Answer(result, {});
  const extras: AnswerExtras = answer.extras;
  let data = answer.data as Json;
  const next: Array<Step> = [...(extras.next ?? [])];
  let work: Required<NonNullable<AnswerExtras["work"]>> | undefined;
  // a dry run or a preview accepts no work, even of an operation that does
  if (definition?.spec.async !== undefined && !changesNothing(operation, validated)) {
    if (extras.work === undefined)
      return failureOf("INTERNAL", { message: `${id} accepted work without answering its id` });
    work = { ...extras.work, state: "working" };
    next.unshift(waitStep(catalog, definition.spec.async.monitor, extras.work.id));
  } else if (extras.work !== undefined) {
    work = { ...extras.work, state: extras.work.state ?? "working" };
    if (work.state === "working" && validated.echo["wait"] !== true)
      next.unshift(waitStep(catalog, id, work.id));
  }
  const reports = outputsOf(operation).filter((output) => output["batch"] !== true);
  const outputName = extras.output;
  if (reports.length > 1 && outputName === undefined)
    return failureOf("INTERNAL", {
      message: `${id} declares several outputs and its answer names none`,
    });
  const output =
    outputName === undefined
      ? reports[0]
      : reports.find((candidate) => refName(candidate["schemaRef"] as string) === outputName);
  const selection = selectionOf(operation, validated, output);
  if (selection instanceof ToolFailure) return selection;
  if (selection !== undefined) data = project(data, selection.records, selection.plan);
  if (extras.page?.nextCursor !== undefined)
    next.push({
      operation: id,
      arguments: { ...validated.echo, cursor: extras.page.nextCursor },
      reason: "the next page",
    });
  return {
    ok: true,
    data,
    ...(extras.unchanged === true ? { unchanged: true } : {}),
    meta: {
      ...baseMeta(
        catalog,
        id,
        typeof output?.["schemaVersion"] === "string"
          ? output["schemaVersion"]
          : schemaVersionOf(operation),
      ),
      ...(reports.length > 1 && outputName !== undefined ? { output: outputName } : {}),
      ...(work === undefined ? {} : { work: work as unknown as Json }),
      ...(extras.warnings === undefined || extras.warnings.length === 0
        ? {}
        : { warnings: extras.warnings as unknown as Json }),
      ...(extras.coverage === undefined ? {} : { coverage: extras.coverage }),
      ...(selection?.plan.meta === undefined ? {} : { fields: [...selection.plan.meta] }),
      ...(extras.page === undefined ? {} : { page: extras.page as unknown as Json }),
      ...(extras.truncated === undefined ? {} : { truncated: extras.truncated as unknown as Json }),
      ...(next.length === 0 ? {} : { next: next as unknown as Json }),
    },
  };
};

/** A failure envelope of an operation that resolved, with the steps the core adds (a monitor's wait again). */
export const operationFailure = (
  core: Core,
  operation: CatalogOperation,
  validated: Validated | undefined,
  failure: ToolFailure,
): Envelope => {
  const id = operation.document["operation"] as string;
  const next: Array<Step> = [];
  if (
    validated !== undefined &&
    conditionOf(failure.code) === "TIMEOUT" &&
    failure.details.work !== undefined
  )
    next.push({ operation: id, arguments: validated.echo, reason: "wait again" });
  return failureEnvelope(core, id, schemaVersionOf(operation), failure, { next });
};

/** The envelope of what the operation's code answered. */
export const answerOf = (
  core: Core,
  catalog: Catalog,
  operation: CatalogOperation,
  validated: Validated,
  outcome: Outcome<unknown>,
): Envelope => {
  if (outcome.kind === "failure")
    return operationFailure(core, operation, validated, outcome.failure);
  const envelope = successEnvelope(catalog, operation, validated, outcome.value);
  return envelope instanceof ToolFailure
    ? operationFailure(core, operation, validated, envelope)
    : envelope;
};

export const refusal = (envelope: Envelope): boolean => {
  const error = envelope["error"];
  return isJsonObject(error) && error["refused"] === true;
};
