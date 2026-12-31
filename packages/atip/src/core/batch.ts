/**
 * A CLI batch (ATIP-0047 2).
 */
import { Effect } from "effect";
import { type Catalog, type CatalogOperation, definitionOf, operationOf } from "../catalog.ts";
import { ToolFailure } from "../codes.ts";
import {
  type AnswerEnvelope,
  baseMeta,
  type Core,
  type ErrorObject,
  errorObject,
  failureEnvelope,
  failureOf,
  schemaVersionOf,
  type Validated,
  withContext,
} from "../core.ts";
import { refName } from "../fields.ts";
import { asSent, type Json, type JsonObject, sortedJson } from "../json.ts";
import {
  Answer,
  type ContextRequest,
  type OperationContext,
  singleHandlerOf,
} from "../operation.ts";
import { validate } from "./check.ts";
import { executeOnce, keyOf } from "./once.ts";
import type { ActiveHost } from "./services.ts";
import { authorizeFailure, resolveArguments, resolveContext, run } from "./user-code.ts";

/** A failure's pointer and message moved under batch item `index` (ATIP-0047 2.2). */
const underItem = (failure: ToolFailure, index: number): ToolFailure => {
  const { details } = failure;
  const prefixed = (field: string | undefined) => `/${index}${field ?? ""}`;
  return failureOf(failure.code, {
    ...details,
    message: `item ${index}: ${details.message}`,
    field: prefixed(details.field),
    ...(details.details === undefined
      ? {}
      : {
          details: details.details.map((detail) => ({ ...detail, field: prefixed(detail.field) })),
        }),
  });
};

/** One item's row of a batch report, without its `index`. */
type ItemResult =
  | { readonly status: "written" | "unchanged"; readonly data: Json }
  | { readonly status: "failed"; readonly error: ErrorObject };

/**
 * One item of a batch as its report holds it, without the `index`. An item that reserves a key is the single request
 * with that key (ATIP-0047 2.5): it runs, replays, conflicts or reconciles in `executeOnce`, and the report keeps the
 * `data` or the `error` of that request's envelope. What else the envelope holds (accepted work, warnings, a page, next
 * steps, a failure's `data`) has no place in a report, as for an item without a key, whose handler's value is reported
 * as it answered it.
 */
const runItem = Effect.fnUntraced(function* <R, RHost>(
  core: Core<R>,
  catalog: Catalog<R>,
  host: ActiveHost<RHost>,
  operation: CatalogOperation<R>,
  validated: Validated,
  context: OperationContext<unknown>,
): Effect.fn.Return<ItemResult, never, R | RHost> {
  if (keyOf(core, operation, validated) !== undefined) {
    const envelope = yield* executeOnce(core, catalog, host, operation, validated, context);
    return envelope.ok
      ? { status: envelope.unchanged === true ? "unchanged" : "written", data: envelope.data }
      : { status: "failed", error: envelope.error };
  }
  const handler = singleHandlerOf(definitionOf(operation));
  const outcome = yield* run(
    core,
    host,
    context,
    () => handler({ call: context, input: validated.values }),
    operation.document.effect === "write",
  );
  if (outcome.kind === "failure")
    return { status: "failed", error: errorObject(core, outcome.failure) };
  const result = outcome.value instanceof Answer ? outcome.value : new Answer(outcome.value, {});
  return {
    status: result.extras.unchanged === true ? "unchanged" : "written",
    data: asSent(result.data),
  };
});

/**
 * A CLI batch (ATIP-0047 2): every item through steps 1-3 first, then each item in order until one fails, an item with
 * an `idempotencyKey` as the single request with that key (2.5). The answer is the batch report: every item written or
 * unchanged, or a stop with `BATCH_INCOMPLETE`.
 */
export const handleBatch = Effect.fnUntraced(function* <R, RHost>(
  core: Core<R>,
  catalog: Catalog<R>,
  host: ActiveHost<RHost>,
  id: string,
  items: ReadonlyArray<unknown>,
): Effect.fn.Return<AnswerEnvelope, never, R | RHost> {
  const { caller, filled } = host;
  const operation = operationOf(catalog, id);
  const { batch, maxItems } = operation.document.input;
  const batchOutput = operation.document.outputs.find((output) => output.batch === true);
  if (batch !== true || maxItems === undefined || batchOutput === undefined)
    return failureEnvelope(
      core,
      id,
      schemaVersionOf(operation),
      failureOf("INPUT_INVALID", {
        message: `${id} takes one input document, not a batch`,
        reason: "BATCH_UNSUPPORTED",
        field: "",
      }),
    );
  const version = schemaVersionOf(operation, true);
  if (items.length === 0 || items.length > maxItems)
    return failureEnvelope(
      core,
      id,
      version,
      items.length === 0
        ? failureOf("INPUT_INVALID", {
            message: "a batch holds at least one item",
            reason: "EMPTY",
            field: "",
          })
        : failureOf("INPUT_TOO_LARGE", {
            message: `the batch has ${items.length} items, over input.maxItems ${maxItems}`,
            reason: "TOO_MANY_ITEMS",
            field: "",
          }),
    );
  const checkedItems: Array<Validated> = [];
  for (const [index, item] of items.entries()) {
    const checked = validate(catalog, operation, item, filled);
    if (checked instanceof ToolFailure)
      return failureEnvelope(core, id, version, underItem(checked, index));
    checkedItems.push(checked);
  }
  const definition = definitionOf(operation);
  const asked: Array<{ readonly item: Validated; readonly request: ContextRequest }> = [];
  // every item's identifiers are resolved before any item is authorized
  for (const [index, item] of checkedItems.entries()) {
    const asking = {
      operation: id,
      binding: catalog.binding,
      ...(caller === undefined ? {} : { caller }),
      request: item.echo,
    };
    const whole = yield* resolveArguments(core, host, operation, item, asking);
    if (whole instanceof ToolFailure)
      return failureEnvelope(core, id, version, underItem(whole, index));
    asked.push({
      item: whole,
      request: whole === item ? asking : { ...asking, request: whole.echo },
    });
  }
  // every item is authorized before any item runs, as every item is validated: a refused item leaves nothing written
  for (const [index, { item, request }] of asked.entries()) {
    const refused = yield* authorizeFailure(core, host, { ...request, arguments: item.values });
    if (refused !== undefined) return failureEnvelope(core, id, version, underItem(refused, index));
  }
  const name = refName(batchOutput.schemaRef);
  const report: Array<JsonObject> = [];
  const contexts: Array<JsonObject | undefined> = [];
  for (const [index, { item, request }] of asked.entries()) {
    const resolved = yield* resolveContext(core, host, definition, item, request);
    let result: ItemResult;
    if (resolved instanceof ToolFailure)
      result = { status: "failed", error: errorObject(core, resolved) };
    else {
      contexts.push(resolved);
      const handlerContext: OperationContext<unknown> = {
        ...request,
        ...(resolved === undefined ? {} : { context: resolved }),
        progress: () => Effect.void,
        emit: () => Effect.die(new Error(`${id} has no stream output to emit an event on`)),
      };
      result = yield* runItem(core, catalog, host, operation, item, handlerContext);
    }
    report.push({ index, ...result });
    if (result.status !== "failed") continue;
    for (let rest = index + 1; rest < items.length; rest++)
      report.push({ index: rest, status: "skipped" });
    const skipped = items.length - index - 1;
    const incomplete = failureOf("BATCH_INCOMPLETE", {
      message: `item ${index} of ${items.length} failed (${result.error.code}): ${index} written, ${skipped} skipped`,
      field: `/${index}`,
      data: { items: report },
    });
    return withContext(
      failureEnvelope(core, id, version, incomplete, { output: name }),
      shared(contexts),
    );
  }
  return withContext(
    {
      ok: true,
      data: { items: report },
      meta: { ...baseMeta(catalog, id, version), output: name },
    },
    shared(contexts),
  );
});

/**
 * The one context of a batch's items (ATIP-0001 1.6), or `undefined` when an item resolved none or another one. ATIP-0047 2 says nothing of `meta.context` on a batch report, and one `meta` cannot hold several contexts.
 */
const shared = (contexts: ReadonlyArray<JsonObject | undefined>): JsonObject | undefined => {
  const [first] = contexts;
  return first !== undefined &&
    contexts.every((each) => each !== undefined && sortedJson(each) === sortedJson(first))
    ? first
    : undefined;
};
