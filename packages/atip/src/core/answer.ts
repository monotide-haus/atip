/**
 * The envelope of what an operation's code answered: projection, page step, accepted work (ATIP-0001 1, ATIP-0030, ATIP-0044 1).
 */
import type { Catalog, CatalogOperation } from "../catalog.ts";
import type { OutputDocument } from "../catalog/documents.ts";
import { conditionOf, type Step, ToolFailure } from "../codes.ts";
import {
  type AnswerEnvelope,
  baseMeta,
  type Core,
  type FailureEnvelope,
  failureEnvelope,
  failureOf,
  schemaVersionOf,
  type SuccessEnvelope,
  type Validated,
} from "../core.ts";
import { fieldsFailure, relationsOf } from "./check.ts";
import { project, refName, type Selection, selectionPlan } from "../fields.ts";
import { asSent, stringsIn } from "../json.ts";
import { Answer, type AnswerExtras, type AnyOperation } from "../operation.ts";

/** The operations of a catalog that are a monitor, with the start operation's async declaration. */
const startOf = (catalog: Catalog, monitor: string): AnyOperation<unknown> | undefined =>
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
  const { values } = validated;
  return (
    values["dryRun"] === true ||
    (operation.definition?.spec.effect === "destructive" && values["commit"] !== true)
  );
};

/** `envelope` without the mark `successEnvelope` leaves for a batch report: what a single request is answered. */
export const published = (envelope: AnswerEnvelope): AnswerEnvelope => {
  if (!envelope.ok || envelope.unchanged !== true) return envelope;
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
  output: OutputDocument | undefined,
): { readonly records: string; readonly plan: Selection } | ToolFailure | undefined => {
  if (output?.fields === undefined) return undefined;
  const { fields } = output;
  const requested = stringsIn(validated.echo["fields"]);
  const unknown =
    requested === undefined ? undefined : fieldsFailure(operation, [output], requested);
  if (
    unknown !== undefined &&
    (operation.document.effect === "read" || changesNothing(operation, validated))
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
): SuccessEnvelope | ToolFailure => {
  const id = operation.document.operation;
  const definition = operation.definition;
  const answer = result instanceof Answer ? result : new Answer(result, {});
  const extras: AnswerExtras = answer.extras;
  let data = asSent(answer.data);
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
  const reports = operation.document.outputs.filter((output) => output.batch !== true);
  const outputName = extras.output;
  if (reports.length > 1 && outputName === undefined)
    return failureOf("INTERNAL", {
      message: `${id} declares several outputs and its answer names none`,
    });
  const output =
    outputName === undefined
      ? reports[0]
      : reports.find((candidate) => refName(candidate.schemaRef) === outputName);
  const selection = selectionOf(operation, validated, output);
  if (selection instanceof ToolFailure) return selection;
  if (selection !== undefined) data = project(data, selection.records, selection.plan);
  if (
    catalog.contractVersion === "2.0" &&
    extras.included !== undefined &&
    extras.included.length > 0
  )
    return failureOf("INTERNAL", {
      message: `${id} emitted meta.included on contract 2.0 (ATIP-0032 2.2)`,
    });
  if (catalog.contractVersion === "2.0" && extras.page?.nextCursor !== undefined)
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
      ...baseMeta(catalog, id, output?.schemaVersion ?? schemaVersionOf(operation)),
      ...(reports.length > 1 && outputName !== undefined ? { output: outputName } : {}),
      ...(work === undefined ? {} : { work: work }),
      ...(extras.warnings === undefined || extras.warnings.length === 0
        ? {}
        : { warnings: extras.warnings }),
      ...(extras.coverage === undefined ? {} : { coverage: extras.coverage }),
      ...(selection?.plan.meta === undefined ? {} : { fields: [...selection.plan.meta] }),
      ...(extras.page === undefined ? {} : { page: extras.page }),
      ...(extras.truncated === undefined ? {} : { truncated: extras.truncated }),
      ...(extras.included === undefined || extras.included.length === 0
        ? {}
        : { included: extras.included }),
      ...(next.length === 0 ? {} : { next: next }),
    },
  };
};

/** A failure envelope of an operation that resolved, with the steps the core adds (a monitor's wait again). */
export const operationFailure = (
  core: Core,
  operation: CatalogOperation,
  validated: Validated | undefined,
  failure: ToolFailure,
): FailureEnvelope => {
  const id = operation.document.operation;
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
): AnswerEnvelope => {
  if (outcome.kind === "failure")
    return operationFailure(core, operation, validated, outcome.failure);
  const envelope = successEnvelope(catalog, operation, validated, outcome.value);
  return envelope instanceof ToolFailure
    ? operationFailure(core, operation, validated, envelope)
    : envelope;
};

export const refusal = (envelope: AnswerEnvelope): boolean =>
  !envelope.ok && envelope.error.refused;
