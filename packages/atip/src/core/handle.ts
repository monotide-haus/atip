/**
 * One request on a binding's catalog (ATIP-0024 1.1), to one envelope or a stream of lines (ATIP-0045 1).
 */
import { Cause, Context, Deferred, Effect, Exit, Queue, Stream } from "effect";
import * as SecureRandom from "effect/crypto/SecureRandom";
import { type Catalog, definitionOf, operationOf } from "../catalog.ts";
import { withoutPlanDigest } from "../catalog/projection.ts";
import { ToolFailure } from "../codes.ts";
import {
  type AnswerEnvelope,
  CONTRACT,
  type Core,
  type CoreReply,
  failureEnvelope,
  failureOf,
  type Request,
  schemaVersionOf,
  single,
  tooLarge,
  unresolved,
  type Validated,
  withContext,
} from "../core.ts";
import { fingerprintOf } from "../idempotency.ts";
import { asSent, type JsonObject } from "../json.ts";
import type { OperationContext } from "../operation.ts";
import { sha256Hex } from "../plan.ts";
import { isValidStreamEventId } from "../wire/index.ts";
import { operationFailure, published, refusal } from "./answer.ts";
import { schemaAnswer, skillsGetAnswer, skillsListAnswer, unlisted } from "./builtins.ts";
import { constraintFailure, validate } from "./check.ts";
import { executeOnce } from "./once.ts";
import { CurrentHost } from "./services.ts";
import { authorizeFailure, reportDefect, resolveArguments, resolveContext } from "./user-code.ts";

/**
 * A request with the key its MCP server gives it (ATIP-0043 1 step 9): a fresh one, or one of the operation, the payload
 * and an identity of the call the embedder knows, so that the same call delivered twice runs once and another operation
 * or payload is another key. A call that a declared constraint would refuse with a key has none.
 */
const withServerKey = Effect.fnUntraced(function* (
  core: Core,
  catalog: Catalog,
  id: string,
  validated: Validated,
): Effect.fn.Return<Validated> {
  if (catalog.binding !== "mcp" || !catalog.mcpFillsKeys) return validated;
  const declaration = operationOf(core.catalog, id);
  if (
    !declaration.arguments.some((argument) => argument.name === "idempotencyKey") ||
    // any value stands for the key: a rule asks whether it is given
    constraintFailure(
      declaration,
      { ...validated.echo, idempotencyKey: "mcp:" },
      "idempotencyKey",
    ) !== undefined
  )
    return validated;
  const { callIdentity } = yield* CurrentHost;
  const key = `mcp:${
    callIdentity === undefined
      ? SecureRandom.uuidV4Unsafe()
      : sha256Hex(
          new TextEncoder().encode(
            JSON.stringify([callIdentity, id, fingerprintOf(declaration, validated)]),
          ),
        )
  }`;
  return { ...validated, key, values: { ...validated.values, idempotencyKey: key } };
});

/** One request on a binding's catalog (ATIP-0024 1.1), to one envelope or a stream; the binding tells of it in `CurrentHost`. */
export const handle = Effect.fnUntraced(function* (
  core: Core,
  catalog: Catalog,
  request: Request,
): Effect.fn.Return<CoreReply, never, unknown> {
  const context = yield* CurrentHost;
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
      context.planDigestHidden === true && operation.document.planMemory !== undefined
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
  const validated = yield* resolveArguments(core, operation, checked, asking);
  if (validated instanceof ToolFailure)
    return single(operationFailure(core, operation, checked, validated));
  const request_ = validated === checked ? asking : { ...asking, request: validated.echo };
  // after the input passed validation and before any code of the operation runs: the context resolver, the handler, and
  // the answers of the discovery builtins when the tool asks for them
  const refused = yield* authorizeFailure(core, {
    ...request_,
    arguments: validated.values,
  });
  if (refused !== undefined) return single(operationFailure(core, operation, validated, refused));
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
  const streamOutput = operation.document.outputs.find((output) => output.kind === "stream");
  const startLine: JsonObject = {
    type: "start",
    contract: CONTRACT,
    contractVersion: catalog.contractVersion,
    tool: catalog.tool,
    toolVersion: catalog.toolVersion,
    operation: id,
    schemaVersion: schemaVersionOf(operation),
  };
  const definition = definitionOf(operation);
  // the context, before a key is reserved (ATIP-0024 1.1 step 4); every answer from here on carries it (5.7)
  const resolved = yield* resolveContext(core, definition, validated, request_);
  if (resolved instanceof ToolFailure)
    return single(operationFailure(core, operation, validated, resolved));
  const lines = yield* Queue.unbounded<JsonObject, Cause.Done>();
  /** What the answer waits for: `stream` at the start line, or the envelope of a run that refused before it. */
  const first = Deferred.makeUnsafe<"stream" | AnswerEnvelope>();
  const start = (): void => {
    if (Deferred.doneUnsafe(first, Exit.succeed("stream" as const)))
      Queue.offerUnsafe(lines, startLine);
  };
  const services = yield* Effect.context<unknown>();
  const { progress } = context;
  const handlerContext: OperationContext<unknown> = {
    ...request_,
    ...(resolved === undefined ? {} : { context: resolved }),
    // a report, not a control channel: whatever the binding does with it never reaches the handler
    progress: (message) =>
      progress === undefined
        ? Effect.void
        : Effect.suspend(() => progress(message)).pipe(
            // failure-policy: a report the binding could not deliver is dropped, as the CLI and HTTP drop every one
            Effect.catchDefect(() => Effect.void),
            // the binding's services are the request's; what the handler reports from keeps its own span
            Effect.updateContext((own: Context.Context<never>) => Context.merge(services, own)),
          ),
    emit: (event, options) => {
      if (streamOutput === undefined)
        return Effect.die(new Error(`${id} has no stream output to emit an event on`));
      if (options?.id !== undefined && !isValidStreamEventId(options.id))
        return Effect.die(
          new Error(
            `stream event id must be a non-empty single-line string without CR, LF, or NUL`,
          ),
        );
      return Effect.sync(() => {
        start();
        Queue.offerUnsafe(
          lines,
          options?.id !== undefined
            ? { type: "event", id: options.id, data: asSent(event) }
            : { type: "event", data: asSent(event) },
        );
      });
    },
  };
  const keyed = yield* withServerKey(core, catalog, id, validated);
  const running = Effect.map(
    executeOnce(core, catalog, operation, keyed, handlerContext),
    (envelope) => withContext(published(envelope), resolved),
  );
  if (streamOutput === undefined) return single(yield* running);
  // the run is not the reader's: it goes on when the lines are read no more, and drops what it still emits
  yield* running.pipe(
    Effect.flatMap((envelope) => {
      // a stream starts at its first event, or at the end of a run that did not refuse (ATIP-0045 1.3)
      if (refusal(envelope) && Deferred.doneUnsafe(first, Exit.succeed(envelope)))
        return Effect.void;
      start();
      Queue.offerUnsafe(lines, { type: "end", result: envelope });
      return Queue.end(lines);
    }),
    // failure-policy: a request still waiting fails with it; once the stream has started its reader may be gone, so
    // the `defect` hook is told too
    Effect.catchCause((cause) =>
      Deferred.doneUnsafe(first, Exit.failCause(cause))
        ? Effect.void
        : Effect.andThen(reportDefect(Cause.squash(cause)), Queue.failCause(lines, cause)),
    ),
    Effect.forkDetach({ startImmediately: true }),
  );
  const answer = yield* context.interruptible(Deferred.await(first));
  if (answer !== "stream") return single(answer);
  return {
    kind: "stream",
    lines: Stream.ensuring(Stream.fromQueue(lines), Queue.shutdown(lines)),
  };
});
