/**
 * One request on a binding's catalog (ATIP-0024 1.1), to one envelope or a stream of lines (ATIP-0045 1).
 */
import { type Catalog, type CatalogOperation, withoutPlanDigest } from "../catalog.ts";
import { ToolFailure } from "../codes.ts";
import {
  type Answer_,
  CONTRACT,
  type Core,
  failureEnvelope,
  failureOf,
  type HostContext,
  outputsOf,
  type Request,
  schemaVersionOf,
  single,
  tooLarge,
  unresolved,
  type Validated,
  withContext,
} from "../core.ts";
import { operationFailure, published } from "./answer.ts";
import { schemaAnswer, skillsGetAnswer, skillsListAnswer, unlisted } from "./builtins.ts";
import { validate } from "./check.ts";
import { executeOnce } from "./once.ts";
import {
  authorizeFailure,
  authorizes,
  hosts,
  resolveArguments,
  resolveContext,
} from "./user-code.ts";
import { fingerprintOf } from "../idempotency.ts";
import { isJsonObject, type Json, type JsonObject } from "../json.ts";
import type { AnyOperation, OperationContext } from "../operation.ts";
import { sha256Hex } from "../plan.ts";
import { isValidStreamEventId } from "../wire/index.ts";

/** A queue of stream lines a handler emits while it runs. */
const channel = () => {
  const buffer: Array<JsonObject> = [];
  let wake: (() => void) | undefined;
  let closed = false;
  return {
    push(line: JsonObject) {
      buffer.push(line);
      wake?.();
    },
    close() {
      closed = true;
      wake?.();
    },
    async *drain(): AsyncIterable<JsonObject> {
      for (;;) {
        while (buffer.length > 0) yield buffer.shift() as JsonObject;
        if (closed) return;
        await new Promise<void>((resolve) => {
          wake = resolve;
        });
        wake = undefined;
      }
    },
  };
};

/**
 * A request with the key its MCP server gives it (ATIP-0043 1 step 9): a fresh one, or one of the operation, the payload
 * and an identity of the call the embedder knows, so that the same call delivered twice runs once and another operation
 * or payload is another key.
 */
const withServerKey = (
  core: Core,
  catalog: Catalog,
  id: string,
  validated: Validated,
  callIdentity: string | undefined,
): Validated => {
  if (catalog.binding !== "mcp" || !catalog.mcpFillsKeys) return validated;
  const declaration = core.catalog.operations.get(id) as CatalogOperation;
  if (!declaration.arguments.some((argument) => argument.name === "idempotencyKey"))
    return validated;
  const key = `mcp:${
    callIdentity === undefined
      ? crypto.randomUUID()
      : sha256Hex(
          new TextEncoder().encode(
            JSON.stringify([callIdentity, id, fingerprintOf(declaration, validated)]),
          ),
        )
  }`;
  return { ...validated, key, values: { ...(validated.values as object), idempotencyKey: key } };
};

/** One request on a binding's catalog (ATIP-0024 1.1), to one envelope or a stream. */
export const handle = async (
  core: Core,
  catalog: Catalog,
  request: Request,
  context: HostContext = {},
): Promise<Answer_> => {
  const operation = catalog.operations.get(request.operation);
  if (operation === undefined) return single(unresolved(core, catalog, request.operation));
  const id = request.operation;
  const document = request.arguments ?? {};
  const large = tooLarge(
    core,
    operation,
    context.bytes ?? new TextEncoder().encode(JSON.stringify(document)).length,
  );
  if (large !== undefined) return single(large);
  const checked = validate(catalog, operation, document, context.filled);
  if (checked instanceof ToolFailure) {
    const refused = failureEnvelope(core, id, schemaVersionOf(operation), checked);
    return single(
      context.planDigestHidden === true && operation.document["planMemory"] !== undefined
        ? unlisted(refused)
        : refused,
    );
  }
  const asking = {
    operation: id,
    binding: catalog.binding,
    ...(context.caller === undefined ? {} : { caller: context.caller }),
    request: checked.echo,
  };
  // the whole identifiers, before anything decides on them, reserves a key, computes a plan or reads a cursor
  const validated = await resolveArguments(core, operation, checked, asking, context);
  if (validated instanceof ToolFailure)
    return single(operationFailure(core, operation, checked, validated));
  const request_ = validated === checked ? asking : { ...asking, request: validated.echo };
  hosts.set(request_, context);
  // after the input passed validation and before any code of the operation runs: the context resolver, the handler, and
  // the answers of the discovery builtins when the tool asks for them
  if (authorizes(core, id)) {
    const refused = await authorizeFailure(
      core,
      { ...request_, arguments: validated.values as Readonly<Record<string, unknown>> },
      context.defect,
    );
    if (refused !== undefined) return single(operationFailure(core, operation, validated, refused));
  }
  if (id === "schema")
    return schemaAnswer(
      core,
      context.planDigestHidden === true ? withoutPlanDigest(catalog) : catalog,
      validated.echo,
    );
  if (id === "skills.list") return single(skillsListAnswer(core, catalog, operation, validated));
  if (id === "skills.get") return single(skillsGetAnswer(core, catalog, operation, validated));
  if (validated.echo["cursor"] === "") {
    // an empty cursor was printed by no operation (ATIP-0019 4.1, ATIP-0028 1.2): the first page is the way on
    return single(
      failureEnvelope(
        core,
        id,
        schemaVersionOf(operation),
        failureOf("CURSOR_INVALID", {
          message: "an empty cursor was printed by no operation",
          reason: "FOREIGN",
          field: "/cursor",
          hint: { text: "start again from the first page: repeat the request without cursor" },
        }),
      ),
    );
  }
  const streamOutput = outputsOf(operation).find((output) => output["kind"] === "stream");
  const lines = channel();
  const startLine: JsonObject = {
    type: "start",
    contract: CONTRACT,
    contractVersion: catalog.contractVersion,
    tool: catalog.tool,
    toolVersion: catalog.toolVersion,
    operation: id,
    schemaVersion: schemaVersionOf(operation),
  };
  const definition = operation.definition as AnyOperation;
  // the context, before a key is reserved (ATIP-0024 1.1 step 4); every answer from here on carries it (5.7)
  const resolved = await resolveContext(core, definition, validated, request_);
  if (resolved instanceof ToolFailure)
    return single(operationFailure(core, operation, validated, resolved));
  let started = false;
  const firstEvent = Promise.withResolvers<"event">();
  const handlerContext: OperationContext<unknown> = {
    ...request_,
    ...(resolved === undefined ? {} : { context: resolved }),
    // a report, not a control channel: whatever the binding does with it never reaches the handler
    progress: (message) => {
      try {
        context.progress?.(message);
      } catch {
        // a report the binding could not deliver is dropped, as the CLI and HTTP drop every one
      }
    },
    emit: async (event, options) => {
      if (streamOutput === undefined)
        throw new Error(`${id} has no stream output to emit an event on`);
      if (options?.id !== undefined && !isValidStreamEventId(options.id)) {
        throw new Error(
          `stream event id must be a non-empty single-line string without CR, LF, or NUL`,
        );
      }
      if (!started) {
        started = true;
        lines.push(startLine);
        firstEvent.resolve("event");
      }
      lines.push(
        options?.id !== undefined
          ? { type: "event", id: options.id, data: event as Json }
          : { type: "event", data: event as Json },
      );
    },
  };
  hosts.set(handlerContext, context);
  const keyed = withServerKey(core, catalog, id, validated, context.callIdentity);
  const running = executeOnce(core, catalog, operation, keyed, handlerContext).then((envelope) =>
    withContext(published(envelope), resolved),
  );
  if (streamOutput === undefined) return single(await running);
  // a stream starts at its first event, or at the end of a run that did not refuse (ATIP-0045 1.3)
  const first = await Promise.race([running.then(() => "done" as const), firstEvent.promise]);
  if (first === "done" && !started) {
    const envelope = await running;
    const error = envelope["error"];
    if (isJsonObject(error) && error["refused"] === true) return single(envelope);
    started = true;
    lines.push(startLine);
  }
  void running.then((envelope) => {
    lines.push({ type: "end", result: envelope });
    lines.close();
  });
  return { kind: "stream", lines: lines.drain() };
};
