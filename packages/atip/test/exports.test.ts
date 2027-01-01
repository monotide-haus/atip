/**
 * Guards the public export surface of `@monotide/atip` across all four entrypoints (`.`, `./validate`, `./zod`,
 * `./effect`) so a patch edit cannot silently drop a runtime or type re-export before publish.
 */
import { describe, expect, test } from "bun:test";
import * as atipEffect from "../src/effect.ts";
import * as atipRoot from "../src/index.ts";
import type {
  AnswerExtras,
  AnyDefinedError,
  AnyOperation,
  AnyOutput,
  ArgumentDocument,
  ArgumentObject,
  ArgumentsOf,
  ArtifactOutput,
  Authentication,
  Authorize,
  AuthorizeRequest,
  BatchItem,
  BatchReport,
  Binding,
  Builtin,
  Catalog,
  CatalogData,
  CatalogOperation,
  CliFacts,
  CliInput,
  CliIo,
  Collection,
  CollectionDocument,
  CollectionSpec,
  CollectionSummary,
  Condition,
  Constraint,
  ContextRequest,
  CoreAnswer,
  CoreCode,
  CoreFailure,
  DataOf,
  DefinedError,
  DefinedWarning,
  DestructiveHandler,
  DiscoveryCache,
  EmitOptions,
  EndLine,
  Envelope,
  ErrorDefinition,
  ErrorDetail,
  ErrorObject,
  EventLine,
  FailureDetails,
  FailureEnvelope,
  FailureOf,
  FetchHandlerOptions,
  FieldsDeclaration,
  Guide,
  GuideSpec,
  Handler,
  HeldOutcome,
  Hint,
  HttpStep,
  Idempotency,
  IdempotencyRow,
  IdempotencyStore,
  Included,
  InputSchema,
  Json,
  JsonObject,
  JsonRpcMessage,
  JsonSchema,
  Level,
  McpHandler,
  McpHandlerOptions,
  McpTool,
  Meta,
  Observation,
  Operation,
  OperationContext,
  OperationDocument,
  OperationSpec,
  Output,
  OutputSchema,
  Page,
  Plan,
  QueryField,
  QueryLimits,
  QueryRegistry,
  ReasonEntry,
  ReasonText,
  Reconciled,
  Reconciliation,
  RegistryEntry,
  Relation,
  ReportOutput,
  Request,
  RequestContext,
  Reservation,
  ResolvedPath,
  Route,
  RouteSegment,
  SchemasDocument,
  ServicesOf,
  StartLine,
  Step,
  StepLike,
  StreamLine,
  StreamOutput,
  SuccessEnvelope,
  Tool,
  ToolOptions,
  ToolSpec,
  Tree,
  TreeEntry,
  Truncated,
  Validator,
  ValueType,
  Warning,
  WarningEntry,
  Work,
  WorkState,
} from "../src/index.ts";
import * as atipClient from "../src/client/index.ts";
import * as atipGenerate from "../src/generate/index.ts";
import * as atipValidate from "../src/validate.ts";
import * as atipZod from "../src/zod.ts";
import expectedExports from "./export-surface.json" with { type: "json" };

/** Compile-time check that every documented public type remains exported from `@monotide/atip`. */
type PublicTypeSurface = {
  AnswerExtras: AnswerExtras;
  AnyDefinedError: AnyDefinedError;
  AnyOperation: AnyOperation;
  AnyOutput: AnyOutput;
  ArgumentDocument: ArgumentDocument;
  ArgumentObject: ArgumentObject;
  ArgumentsOf: ArgumentsOf<InputSchema>;
  ArtifactOutput: ArtifactOutput;
  Authentication: Authentication;
  Authorize: Authorize;
  AuthorizeRequest: AuthorizeRequest;
  BatchItem: BatchItem;
  BatchReport: BatchReport;
  Binding: Binding;
  Builtin: Builtin;
  Catalog: Catalog;
  CatalogData: CatalogData;
  CatalogOperation: CatalogOperation;
  CliFacts: CliFacts;
  CliInput: CliInput;
  CliIo: CliIo;
  Collection: Collection;
  CollectionDocument: CollectionDocument;
  CollectionSpec: CollectionSpec;
  CollectionSummary: CollectionSummary;
  Condition: Condition;
  Constraint: Constraint;
  ContextRequest: ContextRequest;
  CoreAnswer: CoreAnswer;
  CoreCode: CoreCode;
  CoreFailure: CoreFailure;
  DataOf: DataOf<OutputSchema>;
  DefinedError: DefinedError;
  DefinedWarning: DefinedWarning;
  DestructiveHandler: DestructiveHandler<unknown, unknown, CoreFailure>;
  DiscoveryCache: DiscoveryCache;
  EmitOptions: EmitOptions;
  EndLine: EndLine;
  Envelope: Envelope;
  ErrorDefinition: ErrorDefinition<string, string>;
  ErrorDetail: ErrorDetail;
  ErrorObject: ErrorObject;
  EventLine: EventLine;
  FailureDetails: FailureDetails;
  FailureEnvelope: FailureEnvelope;
  FailureOf: FailureOf<AnyDefinedError>;
  FetchHandlerOptions: FetchHandlerOptions;
  FieldsDeclaration: FieldsDeclaration;
  Guide: Guide;
  GuideSpec: GuideSpec;
  Handler: Handler<unknown, unknown, CoreFailure>;
  HeldOutcome: HeldOutcome;
  Hint: Hint;
  HttpStep: HttpStep;
  Idempotency: Idempotency;
  IdempotencyRow: IdempotencyRow;
  IdempotencyStore: IdempotencyStore;
  Included: Included;
  InputSchema: InputSchema;
  Json: Json;
  JsonObject: JsonObject;
  JsonRpcMessage: JsonRpcMessage;
  JsonSchema: JsonSchema;
  Level: Level;
  McpHandler: McpHandler;
  McpHandlerOptions: McpHandlerOptions;
  McpTool: McpTool;
  Meta: Meta;
  Observation: Observation;
  Operation: Operation;
  OperationContext: OperationContext;
  OperationDocument: OperationDocument;
  OperationSpec: OperationSpec<InputSchema, readonly AnyOutput[], AnyDefinedError>;
  Output: Output;
  OutputSchema: OutputSchema;
  Page: Page;
  Plan: Plan<unknown>;
  QueryField: QueryField;
  QueryLimits: QueryLimits;
  QueryRegistry: QueryRegistry;
  ReasonEntry: ReasonEntry;
  ReasonText: ReasonText;
  Reconciled: Reconciled<unknown>;
  Reconciliation: Reconciliation<unknown, unknown, CoreFailure>;
  RegistryEntry: RegistryEntry;
  Relation: Relation;
  ReportOutput: ReportOutput;
  Request: Request;
  RequestContext: RequestContext;
  Reservation: Reservation;
  ResolvedPath: ResolvedPath;
  Route: Route;
  RouteSegment: RouteSegment;
  SchemasDocument: SchemasDocument;
  ServicesOf: ServicesOf<[]>;
  StartLine: StartLine;
  Step: Step;
  StepLike: StepLike;
  StreamLine: StreamLine;
  StreamOutput: StreamOutput;
  SuccessEnvelope: SuccessEnvelope;
  Tool: Tool;
  ToolOptions: ToolOptions;
  ToolSpec: ToolSpec;
  Tree: Tree;
  TreeEntry: TreeEntry;
  Truncated: Truncated;
  Validator: Validator<unknown>;
  ValueType: ValueType;
  Warning: Warning;
  WarningEntry: WarningEntry;
  Work: Work;
  WorkState: WorkState;
};

describe("public export surface (@monotide/atip)", () => {
  test("every entrypoint exports the exact expected runtime symbols", () => {
    const actual = {
      ".": Object.keys(atipRoot).toSorted(),
      "./validate": Object.keys(atipValidate).toSorted(),
      "./zod": Object.keys(atipZod).toSorted(),
      "./effect": Object.keys(atipEffect).toSorted(),
      "./client": Object.keys(atipClient).toSorted(),
      "./generate": Object.keys(atipGenerate).toSorted(),
    };
    expect(actual).toEqual(expectedExports);
  });

  test("compile-time public type surface stays intact", () => {
    const marker: keyof PublicTypeSurface = "EmitOptions";
    expect(marker).toBe("EmitOptions");
  });
});
