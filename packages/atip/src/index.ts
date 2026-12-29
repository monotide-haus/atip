/**
 * `@monotide/atip`: the atip/2 contract (spec, contract version 2.0) for a TypeScript tool on Effect 4.
 * `defineOperation` declares an operation whose input and outputs are zod or Effect Schema schemas (D51); the helpers
 * for reserved, shared, `path` and `json` arguments come from `@monotide/atip/zod` and `@monotide/atip/effect`.
 * `defineTool` derives the catalog, the registries, `Input`, the OpenAPI document and `tools/list` from the operations
 * and serves them through one transport-free core, which `runCli`, `fetchHandler` and `mcpHandler` put on the CLI,
 * HTTP and MCP bindings. The wire shapes are Effect Schemas (`Wire`); `@monotide/atip/validate` checks documents against
 * them.
 */
export * from "./wire/index.ts";

export {
  CONDITIONS,
  type Condition,
  conditionOf,
  CORE_CODES,
  type CoreCode,
  type AnyDefinedError,
  type DefinedError,
  type DefinedWarning,
  defineError,
  defineWarning,
  type ErrorDefinition,
  type FailureDetails,
  type FailureOf,
  type ReasonText,
  CoreErrors,
  type CoreFailure,
  SkillNotFound,
  ToolFailure,
  UndeclaredFailure,
  Unverifiable,
  type WorkState,
} from "./codes.ts";
export {
  type AnswerExtras,
  Answer,
  answer,
  type AnyOperation,
  type AnyOutput,
  type ArgumentDocument,
  type ArtifactOutput,
  artifact,
  atLeastOne,
  atMostOne,
  type CliFacts,
  type Constraint,
  type Asked,
  type AskedCommit,
  type AskedEarly,
  type ContextRequest,
  type DestructiveHandler,
  defineOperation,
  type EmitOptions,
  exactlyOne,
  forbids,
  type Handler,
  type Idempotency,
  type Operation,
  type OperationContext,
  type OperationSpec,
  type Plan,
  type Reconciled,
  type Reconciliation,
  type ReportOutput,
  report,
  requires,
  type StreamOutput,
  stream,
  type Validator,
  type ValueType,
} from "./operation.ts";
export type { ArgumentsOf, DataOf, InputSchema, OutputSchema } from "./schema-adapter.ts";
export {
  type Binding,
  type Builtin,
  builtin,
  type Catalog,
  type CatalogOperation,
  type GuideSpec,
  type Level,
  MCP_TOOLS,
  type McpTool,
  type ToolSpec,
} from "./catalog.ts";
export type { CollectionGroup, DeclaredVerb } from "./catalog/documents.ts";
export {
  type Collection,
  type CollectionSpec,
  defineCollection,
  type QueryField,
  type QueryLimits,
  type QueryRegistry,
  type Relation,
} from "./collection.ts";
export { deriveInput } from "./input.ts";
export {
  type HttpStep,
  renderCliStep,
  renderHttpStep,
  renderMcpStep,
  type StepLike,
} from "./steps.ts";
export {
  type Answer_ as CoreAnswer,
  type Authorize,
  type AuthorizeRequest,
  CONTRACT,
  CONTRACT_VERSION,
  type HeldOutcome,
  type IdempotencyRow,
  type IdempotencyStore,
  type Request,
  type RequestContext,
  type Reservation,
  StoreFailure,
} from "./core.ts";
export { memoryIdempotencyStore } from "./core/memory-keys.ts";
export { constraintFailure } from "./core/check.ts";
export { type ResolvedPath, type Route, type RouteSegment, routeResolver } from "./routes.ts";
export { defineTool, type ServicesOf, type Tool, type ToolOptions } from "./tool.ts";
export { type CliIo, processIo, runCli } from "./cli.ts";
export {
  type Authentication,
  type DiscoveryCache,
  type FetchHandlerOptions,
  fetchHandler,
  type Observation,
  toWebHandler,
} from "./http.ts";
export { type JsonRpcMessage, type McpHandler, type McpHandlerOptions, mcpHandler } from "./mcp.ts";
export {
  type FieldsDeclaration,
  formatFieldPath,
  parseFieldPath,
  splitFieldList,
} from "./fields.ts";
export { canonicalJson, PLAN_DIGEST_PATTERN, planDigest } from "./plan.ts";
export { matchShort, shortForm, shortForms, type ShortMatch } from "./short.ts";
export { memoryPlanStore, type PlanStore } from "./plan-memory.ts";
export { filePlanStore } from "./plan-files.ts";
export type { Json, JsonObject, JsonSchema } from "./json.ts";
export { CONDITION_STATUS } from "./openapi.ts";
export { bundleContract } from "./bundle.ts";
