/**
 * A CLI batch (ATIP-0047 2).
 */
import type { Catalog, CatalogOperation } from "../catalog.ts";
import { ToolFailure } from "../codes.ts";
import {
  baseMeta,
  type Core,
  type Envelope,
  errorObject,
  failureEnvelope,
  failureOf,
  outputsOf,
  type RequestContext,
  schemaVersionOf,
  type Validated,
  withContext,
} from "../core.ts";
import { validate } from "./check.ts";
import { executeOnce, keyOf } from "./once.ts";
import {
  authorizeFailure,
  authorizes,
  hosts,
  resolveArguments,
  resolveContext,
  run,
} from "./user-code.ts";
import { refName } from "../fields.ts";
import { type Json, type JsonObject, sortedJson } from "../json.ts";
import {
  Answer,
  type AnyOperation,
  type ContextRequest,
  type Handler,
  type OperationContext,
} from "../operation.ts";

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

/**
 * One item of a batch as its report holds it, without the `index`. An item that reserves a key is the single request
 * with that key (ATIP-0047 2.5): it runs, replays, conflicts or reconciles in `executeOnce`, and the report keeps the
 * `data` or the `error` of that request's envelope. What else the envelope holds (accepted work, warnings, a page, next
 * steps, a failure's `data`) has no place in a report, as for an item without a key, whose handler's value is reported
 * as it answered it.
 */
const runItem = async (
  core: Core,
  catalog: Catalog,
  operation: CatalogOperation,
  validated: Validated,
  context: OperationContext<unknown>,
): Promise<JsonObject> => {
  if (keyOf(core, operation, validated) !== undefined) {
    const envelope = await executeOnce(core, catalog, operation, validated, context);
    return envelope["ok"] === true
      ? {
          status: envelope["unchanged"] === true ? "unchanged" : "written",
          data: envelope["data"] as Json,
        }
      : { status: "failed", error: envelope["error"] as Json };
  }
  const definition = operation.definition as AnyOperation;
  const outcome = await run(core, context, () =>
    (definition.handler as Handler<unknown, unknown, unknown, unknown>)(validated.values, context),
  );
  if (outcome.kind === "failure")
    return { status: "failed", error: errorObject(core, outcome.failure) };
  const result = outcome.value instanceof Answer ? outcome.value : new Answer(outcome.value, {});
  return {
    status: result.extras.unchanged === true ? "unchanged" : "written",
    data: result.data as Json,
  };
};

/**
 * A CLI batch (ATIP-0047 2): every item through steps 1-3 first, then each item in order until one fails, an item with
 * an `idempotencyKey` as the single request with that key (2.5). The answer is the batch report: every item written or
 * unchanged, or a stop with `BATCH_INCOMPLETE`.
 */
export const handleBatch = async (
  core: Core,
  catalog: Catalog,
  id: string,
  items: ReadonlyArray<unknown>,
  context: RequestContext = {},
): Promise<Envelope> => {
  const operation = catalog.operations.get(id) as CatalogOperation;
  const input = operation.document["input"] as JsonObject;
  const batchOutput = outputsOf(operation).find((output) => output["batch"] === true);
  if (input["batch"] !== true || batchOutput === undefined)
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
  const maxItems = input["maxItems"] as number;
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
  const validated: Array<Validated> = [];
  for (const [index, item] of items.entries()) {
    const checked = validate(catalog, operation, item, context.filled);
    if (checked instanceof ToolFailure)
      return failureEnvelope(core, id, version, underItem(checked, index));
    validated.push(checked);
  }
  const definition = operation.definition as AnyOperation;
  const requests: Array<ContextRequest> = [];
  // every item's identifiers are resolved before any item is authorized
  for (const [index, item] of validated.entries()) {
    const asking = {
      operation: id,
      binding: catalog.binding,
      ...(context.caller === undefined ? {} : { caller: context.caller }),
      request: item.echo,
    };
    const whole = await resolveArguments(core, operation, item, asking, context);
    if (whole instanceof ToolFailure)
      return failureEnvelope(core, id, version, underItem(whole, index));
    validated[index] = whole;
    requests.push(whole === item ? asking : { ...asking, request: whole.echo });
  }
  // every item is authorized before any item runs, as every item is validated: a refused item leaves nothing written
  if (authorizes(core, id))
    for (const [index, item] of validated.entries()) {
      const refused = await authorizeFailure(
        core,
        {
          ...(requests[index] as ContextRequest),
          arguments: item.values as Readonly<Record<string, unknown>>,
        },
        context.defect,
      );
      if (refused !== undefined)
        return failureEnvelope(core, id, version, underItem(refused, index));
    }
  const name = refName(batchOutput["schemaRef"] as string);
  const report: Array<JsonObject> = [];
  const contexts: Array<JsonObject | undefined> = [];
  for (const [index, item] of validated.entries()) {
    const request = requests[index] as ContextRequest;
    hosts.set(request, context);
    const resolved = await resolveContext(core, definition, item, request);
    let result: JsonObject;
    if (resolved instanceof ToolFailure)
      result = { status: "failed", error: errorObject(core, resolved) };
    else {
      contexts.push(resolved);
      const handlerContext: OperationContext<unknown> = {
        ...request,
        ...(resolved === undefined ? {} : { context: resolved }),
        progress: () => {},
        emit: async () => {
          throw new Error(`${id} has no stream output to emit an event on`);
        },
      };
      hosts.set(handlerContext, context);
      result = await runItem(core, catalog, operation, item, handlerContext);
    }
    report.push({ index, ...result });
    if (result["status"] !== "failed") continue;
    for (let rest = index + 1; rest < items.length; rest++)
      report.push({ index: rest, status: "skipped" });
    const skipped = items.length - index - 1;
    const incomplete = failureOf("BATCH_INCOMPLETE", {
      message: `item ${index} of ${items.length} failed (${(result["error"] as JsonObject)["code"] as string}): ${index} written, ${skipped} skipped`,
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
};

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
