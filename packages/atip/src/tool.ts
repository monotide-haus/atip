/**
 * `defineTool`: a tool's collections, operations, errors, warnings and guides become its catalog, its registries and
 * the transport-free `handle`; the three adapters (`runCli`, `fetchHandler`, `mcpHandler`) serve that one core.
 */
import { Effect, Layer } from "effect";
import { buildCatalog, type Binding, type Catalog, type ToolSpec, toolsList } from "./catalog.ts";
import { projectCatalog } from "./catalog/projection.ts";
import { ToolFailure } from "./codes.ts";
import {
  type Answer_,
  type AuthorizeAnswer,
  type AuthorizeRequest,
  type Core,
  type IdempotencyStore,
  type Request,
  type RequestContext,
} from "./core.ts";
import { handleBatch } from "./core/batch.ts";
import { validate } from "./core/check.ts";
import { handle } from "./core/handle.ts";
import { coreLayer, CurrentHost } from "./core/services.ts";
import type { JsonObject } from "./json.ts";
import { openApi } from "./openapi.ts";
import { memoryPlanStore, type PlanStore } from "./plan-memory.ts";

export interface ToolOptions extends ToolSpec {
  /** Where idempotency keys are kept (ATIP-0043 1); required when an operation takes `idempotencyKey`. */
  readonly idempotency?: IdempotencyStore;
  /**
   * Where HTTP and MCP keep the plans they showed (ATIP-0041 1.6), for operations that declare `planMemory`; in memory
   * by default. The CLI keeps them in each operation's `planMemory.directory`.
   */
  readonly plans?: PlanStore;
  /**
   * The environment variable in which the host names the party that reads the CLI's answers (ATIP-0041 1.6). The tool
   * documents it. Unset or empty, nothing is remembered and a commit names its `planDigest`.
   */
  readonly sessionEnv?: string;
  /**
   * The one place a request is authorized, on every binding and for every operation the tool defines: the core asks it
   * after the input document passed validation (ATIP-0038 Table T10 step 11, ATIP-0024 1.1 steps 2-3) and before any code of the
   * operation runs (the `context` resolver, an idempotency key, the handler, a stream, accepted work), once per
   * request and, on a CLI batch, once per item before any item runs. It answers `undefined` to proceed or a
   * `ToolFailure` of a code in the tool's registry (`DENIED.make({ message })` of a defined error) to refuse: the
   * answer is the envelope, HTTP status (ATIP-0014 Table T3), MCP result and CLI exit of a handler that failed the same way before
   * any effect. Only `undefined` proceeds: a throw, a rejection, no answer within `authorizeTimeout`, a failure of a code
   * in no registry and any other value answer `INTERNAL` and the operation does not run.
   */
  readonly authorize?: (request: AuthorizeRequest) => AuthorizeAnswer | Promise<AuthorizeAnswer>;
  /**
   * Milliseconds `authorize` has to answer; a slower answer is a failure (`INTERNAL`), and its late answer is dropped.
   * Without it the core waits as long as `authorize` takes. Only with `authorize`.
   */
  readonly authorizeTimeout?: number;
  /** Whether `authorize` is asked about the discovery builtins `schema`, `skills.list` and `skills.get` too; default `false`. Only with `authorize`. */
  readonly authorizeDiscovery?: boolean;
}

/** A defined tool. */
export interface Tool {
  readonly name: string;
  readonly version: string;
  readonly core: Core;
  /** The environment variable that names the CLI's party, when the tool has one. */
  readonly sessionEnv?: string;
  /** Whether the tool has an `authorize` hook, so that a host can refuse to serve one without it. */
  readonly authorizes: boolean;
  /** The catalog a binding serves (ATIP-0025 2.1); an MCP server over stdio shares the caller's files. */
  catalog(binding: Binding, stdio?: boolean): Catalog;
  /** One request on a binding (ATIP-0024 1.1): one envelope, or a stream of lines. */
  handle(
    binding: Binding,
    request: Request,
    context?: RequestContext & { readonly stdio?: boolean },
  ): Promise<Answer_>;
  /** A CLI batch (ATIP-0047 2). */
  handleBatch(
    operation: string,
    items: ReadonlyArray<unknown>,
    context?: RequestContext,
  ): Promise<JsonObject>;
  /** The OpenAPI 3.2.1 document of the HTTP catalog (ATIP-0052 1). */
  openApi(): JsonObject;
  /** The MCP `tools/list` entries: the effect tools `read`, `write` and `destructive` that have an operation, each with an `enum` of them (ATIP-0040 4.1). The tool serves one tree to every caller, so the list is `public`. */
  toolsList(stdio?: boolean): ReadonlyArray<JsonObject>;
}

/**
 * The tool (core 3): builds the CLI catalog and checks it (every example is a valid input of its operation, every
 * monitor a read operation with `wait` and `timeout`, an idempotency store when a key is offered). Throws on what the
 * catalog cannot say.
 */
export const defineTool = (options: ToolOptions): Tool => {
  const catalog = buildCatalog(options);
  const registry = new Map(catalog.errors.map((entry) => [entry.code, entry]));
  if (
    options.authorize === undefined &&
    (options.authorizeTimeout !== undefined || options.authorizeDiscovery !== undefined)
  )
    throw new Error(
      "authorizeTimeout and authorizeDiscovery belong to authorize: give defineTool an authorize hook",
    );
  if (
    options.authorizeTimeout !== undefined &&
    !(Number.isFinite(options.authorizeTimeout) && options.authorizeTimeout > 0)
  )
    throw new Error(
      `authorizeTimeout is a positive number of milliseconds, not ${String(options.authorizeTimeout)}`,
    );
  const core: Core = {
    catalog,
    registry,
    ...(options.idempotency === undefined ? {} : { idempotency: options.idempotency }),
    ...([...catalog.operations.values()].some(({ document }) => document.planMemory !== undefined)
      ? { plans: options.plans ?? memoryPlanStore() }
      : {}),
    ...(options.authorize === undefined
      ? {}
      : {
          authorization: {
            check: options.authorize,
            discovery: options.authorizeDiscovery ?? false,
            ...(options.authorizeTimeout === undefined
              ? {}
              : { timeout: options.authorizeTimeout }),
          },
        }),
  };
  for (const [id, operation] of catalog.operations) {
    const definition = operation.definition;
    if (definition === undefined) continue;
    for (const [index, example] of definition.spec.examples.entries()) {
      const checked = validate(catalog, operation, example);
      if (checked instanceof ToolFailure)
        throw new Error(
          `${id}: example ${index} is not a valid input: ${checked.details.message} (ATIP-0022 7 rule 11)`,
        );
    }
    const monitor = definition.spec.async?.monitor;
    if (monitor !== undefined) {
      const target = catalog.operations.get(monitor);
      const names = target?.arguments.map((argument) => argument.name) ?? [];
      if (
        target === undefined ||
        target.document.effect !== "read" ||
        !names.includes("wait") ||
        !names.includes("timeout")
      )
        throw new Error(
          `${id}: async.monitor ${monitor} is a read operation of the tool with wait and timeout (ATIP-0044 1.1)`,
        );
      const demanded = target.arguments
        .filter((argument) => argument.required === true && argument.name !== "id")
        .map((argument) => argument.name);
      if (demanded.length > 0)
        throw new Error(
          `${id}: async.monitor ${monitor} requires ${demanded.join(", ")}; a monitor is called with the work's id alone (ATIP-0044 1.1)`,
        );
    }
    if (
      options.idempotency === undefined &&
      operation.arguments.some((argument) => argument.name === "idempotencyKey")
    )
      throw new Error(
        `${id} takes idempotencyKey: give defineTool an idempotency store (ATIP-0043 1)`,
      );
    for (const code of operation.document.errors ?? [])
      if (!registry.has(code)) throw new Error(`${id}: ${code} is in no registry`);
    // the inspection step of an unknown outcome names a read operation of the tool (ATIP-0043 1 step 5), checked on the
    // operation's examples
    const inspect = definition.spec.reconciliation?.inspect;
    if (inspect !== undefined)
      for (const example of definition.spec.examples) {
        const decoded = validate(catalog, operation, example);
        if (decoded instanceof ToolFailure) continue;
        const step = inspect(decoded.values);
        if (catalog.operations.get(step.operation)?.document.effect !== "read")
          throw new Error(
            `${id}: reconciliation.inspect names ${step.operation}, which is no read operation of the tool (ATIP-0043 1 step 5)`,
          );
      }
  }
  const catalogs = new Map<string, Catalog>();
  const catalogOf = (binding: Binding, stdio = false): Catalog => {
    const key = `${binding}:${stdio}`;
    let found = catalogs.get(key);
    if (found === undefined) {
      found = projectCatalog(catalog, binding, stdio);
      catalogs.set(key, found);
    }
    return found;
  };
  // the layers only wrap what the tool was given: they are built here, once, and hold nothing to release
  const run = Effect.runPromiseWith(Effect.runSync(Effect.scoped(Layer.build(coreLayer(core)))));
  return {
    name: options.name,
    version: options.version,
    core,
    ...(options.sessionEnv === undefined ? {} : { sessionEnv: options.sessionEnv }),
    authorizes: options.authorize !== undefined,
    catalog: catalogOf,
    handle: (binding, request, context = {}) =>
      run(
        Effect.provideService(
          handle(core, catalogOf(binding, context.stdio ?? false), request),
          CurrentHost,
          context,
        ),
      ),
    handleBatch: (operation, items, context = {}) =>
      run(
        Effect.provideService(handleBatch(core, catalog, operation, items), CurrentHost, context),
      ),
    openApi: () => openApi(catalogOf("http")),
    toolsList: (stdio = false) => toolsList(catalogOf("mcp", stdio)),
  };
};
