/**
 * `defineTool`: a tool's collections, operations, errors, warnings and guides become its catalog, its registries and
 * the transport-free `handle`; the three adapters (`runCli`, `fetchHandler`, `mcpHandler`) serve that one core.
 */
import { Effect } from "effect";
import {
  buildCatalog,
  type Binding,
  type Catalog,
  type OperationEntry,
  type ToolSpec,
  toolsList,
} from "./catalog.ts";
import { projectCatalog } from "./catalog/projection.ts";
import { ToolFailure } from "./codes.ts";
import {
  type Answer_,
  type Authorize,
  type Core,
  type HostContext,
  type IdempotencyStore,
  type Request,
  type RequestContext,
} from "./core.ts";
import { handleBatch } from "./core/batch.ts";
import { validate } from "./core/check.ts";
import { handle } from "./core/handle.ts";
import { CurrentHost } from "./core/services.ts";
import type { JsonObject } from "./json.ts";
import type { AnyOperation } from "./operation.ts";
import { openApi } from "./openapi.ts";
import { memoryPlanStore, type PlanStore } from "./plan-memory.ts";

/**
 * What `defineTool` takes. The type parameters are its operations and the services that `idempotency`, `plans` and
 * `authorize` need, which `defineTool` infers and joins into the `R` of the `Tool`.
 */
export interface ToolOptions<
  Operations extends ReadonlyArray<OperationEntry<unknown>> = ReadonlyArray<OperationEntry>,
  RIdempotency = never,
  RPlans = never,
  RAuthorize = never,
> extends Omit<ToolSpec, "operations"> {
  /** The operations in catalog order; `builtin.schema`, `builtin.skillsList` and `builtin.skillsGet` place the package's own. */
  readonly operations: Operations;
  /** Where idempotency keys are kept (ATIP-0043 1); required when an operation takes `idempotencyKey`. */
  readonly idempotency?: IdempotencyStore<RIdempotency>;
  /**
   * Where HTTP and MCP keep the plans they showed (ATIP-0041 1.6), for operations that declare `planMemory`; in memory
   * by default. The CLI keeps them in each operation's `planMemory.directory`.
   */
  readonly plans?: PlanStore<RPlans>;
  /**
   * The environment variable in which the host names the party that reads the CLI's answers (ATIP-0041 1.6). The tool
   * documents it. Unset or empty, nothing is remembered and a commit names its `planDigest`.
   */
  readonly sessionEnv?: string;
  /**
   * The one place a request is authorized, on every binding and for every operation the tool defines: the core asks it
   * after the input document passed validation (ATIP-0038 Table T10 step 11, ATIP-0024 1.1 steps 2-3) and before any code of the
   * operation runs (the `context` resolver, an idempotency key, the handler, a stream, accepted work), once per
   * request and, on a CLI batch, once per item before any item runs. It succeeds to proceed, or fails with a
   * `ToolFailure` of a code in the tool's registry (`DENIED.fail({ message })` of a defined error) to refuse: the
   * answer is the envelope, HTTP status (ATIP-0014 Table T3), MCP result and CLI exit of a handler that failed the same way before
   * any effect. Nothing else proceeds: a defect, no answer within `authorizeTimeout`, a failure of a code in no registry
   * and a value answer `INTERNAL`, and the operation does not run. It runs inside the request, with the services the
   * host provided to it, and a caller that leaves interrupts it.
   */
  readonly authorize?: Authorize<RAuthorize>;
  /**
   * Milliseconds `authorize` has to answer; a slower one is interrupted, and the request fails (`INTERNAL`).
   * Without it the core waits as long as `authorize` takes. Only with `authorize`.
   */
  readonly authorizeTimeout?: number;
  /** Whether `authorize` is asked about the discovery builtins `schema`, `skills.list` and `skills.get` too; default `false`. Only with `authorize`. */
  readonly authorizeDiscovery?: boolean;
}

/** The services the code of `Operations` needs. */
export type ServicesOf<Operations extends ReadonlyArray<unknown>> =
  Operations[number] extends infer Entry
    ? Entry extends AnyOperation<infer R>
      ? R
      : never
    : never;

/**
 * A defined tool. `R` is the services its operations, its `authorize` and its stores need. A host provides them around
 * the Effect of each request, and so may give each request its own.
 */
export interface Tool<R = never> {
  readonly name: string;
  readonly version: string;
  readonly core: Core;
  /** The environment variable that names the CLI's party, when the tool has one. */
  readonly sessionEnv?: string;
  /** Whether the tool has an `authorize` hook, so that a host can refuse to serve one without it. */
  readonly authorizes: boolean;
  /** The catalog a binding serves (ATIP-0025 2.1); an MCP server over stdio shares the caller's files. */
  catalog(binding: Binding, stdio?: boolean): Catalog;
  /**
   * One request on a binding (ATIP-0024 1.1): one envelope, or a stream of lines. Interrupted, it stops, unless a write or
   * a commit has begun its effect: that one runs to its end and finishes its key first. The run behind a stream goes on
   * without its reader.
   */
  handle<RContext = never>(
    binding: Binding,
    request: Request,
    context?: RequestContext<RContext> & { readonly stdio?: boolean },
  ): Effect.Effect<Answer_, never, R | RContext>;
  /** A CLI batch (ATIP-0047 2). */
  handleBatch<RContext = never>(
    operation: string,
    items: ReadonlyArray<unknown>,
    context?: RequestContext<RContext>,
  ): Effect.Effect<JsonObject, never, R | RContext>;
  /** The OpenAPI 3.2.1 document of the HTTP catalog (ATIP-0052 1). */
  openApi(): JsonObject;
  /** The MCP `tools/list` entries: the effect tools `read`, `write` and `destructive` that have an operation, each with an `enum` of them (ATIP-0040 4.1). With `describeOperations`, a tool whose operations fit in 4000 characters says what each one does. */
  toolsList(stdio?: boolean, describeOperations?: boolean): ReadonlyArray<JsonObject>;
}

/**
 * The tool (core 3): builds the CLI catalog and checks it (every example is a valid input of its operation, every
 * monitor a read operation with `wait` and `timeout`, an idempotency store when a key is offered). Throws on what the
 * catalog cannot say.
 */
export const defineTool = <
  const Operations extends ReadonlyArray<OperationEntry<unknown>>,
  RIdempotency = never,
  RPlans = never,
  RAuthorize = never,
>(
  options: ToolOptions<Operations, RIdempotency, RPlans, RAuthorize>,
): Tool<ServicesOf<Operations> | RIdempotency | RPlans | RAuthorize> => {
  type R = ServicesOf<Operations> | RIdempotency | RPlans | RAuthorize;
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
  /** `request` for the binding that tells `context` of it, interrupted only where the core lets it be. */
  const told = <A, RContext>(
    request: Effect.Effect<A, never, unknown>,
    context: HostContext<RContext>,
  ): Effect.Effect<A, never, R | RContext> =>
    Effect.uninterruptibleMask((interruptible) =>
      Effect.provideService(
        // unchecked-cast: the core runs the code of the tool and of the binding, whose services these are
        request as Effect.Effect<A, never, R | RContext>,
        CurrentHost,
        { interruptible, ...context },
      ),
    );
  return {
    name: options.name,
    version: options.version,
    core,
    ...(options.sessionEnv === undefined ? {} : { sessionEnv: options.sessionEnv }),
    authorizes: options.authorize !== undefined,
    catalog: catalogOf,
    handle: (binding, request, context = {}) =>
      told(handle(core, catalogOf(binding, context.stdio ?? false), request), context),
    handleBatch: (operation, items, context = {}) =>
      told(handleBatch(core, catalog, operation, items), context),
    openApi: () => openApi(catalogOf("http")),
    toolsList: (stdio = false, describeOperations = false) =>
      toolsList(catalogOf("mcp", stdio), describeOperations),
  };
};
