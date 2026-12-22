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
  ArgumentsOf,
  ArtifactOutput,
  Authentication,
  AuthorizeAnswer,
  AuthorizeRequest,
  Binding,
  Builtin,
  Catalog,
  CliFacts,
  CliIo,
  Collection,
  CollectionSpec,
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
  ErrorDefinition,
  FailureDetails,
  FailureOf,
  FetchHandlerOptions,
  FieldsDeclaration,
  GuideSpec,
  Handler,
  HeldOutcome,
  HttpStep,
  Idempotency,
  IdempotencyRow,
  IdempotencyStore,
  InputSchema,
  JsonObject,
  JsonRpcMessage,
  JsonSchema,
  Level,
  McpHandler,
  McpHandlerOptions,
  McpTool,
  Observation,
  Operation,
  OperationContext,
  OperationSpec,
  OutputSchema,
  Plan,
  QueryField,
  QueryLimits,
  QueryRegistry,
  ReasonText,
  Reconciled,
  Reconciliation,
  Relation,
  ReportOutput,
  Request,
  RequestContext,
  StepLike,
  StreamOutput,
  Tool,
  ToolOptions,
  ToolSpec,
  Validator,
  ValueType,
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
  ArgumentsOf: ArgumentsOf<InputSchema>;
  ArtifactOutput: ArtifactOutput;
  Authentication: Authentication;
  AuthorizeAnswer: AuthorizeAnswer;
  AuthorizeRequest: AuthorizeRequest;
  Binding: Binding;
  Builtin: Builtin;
  Catalog: Catalog;
  CliFacts: CliFacts;
  CliIo: CliIo;
  Collection: Collection;
  CollectionSpec: CollectionSpec;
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
  ErrorDefinition: ErrorDefinition<string, string>;
  FailureDetails: FailureDetails;
  FailureOf: FailureOf<AnyDefinedError>;
  FetchHandlerOptions: FetchHandlerOptions;
  FieldsDeclaration: FieldsDeclaration;
  GuideSpec: GuideSpec;
  Handler: Handler<unknown, unknown, CoreFailure>;
  HeldOutcome: HeldOutcome;
  HttpStep: HttpStep;
  Idempotency: Idempotency;
  IdempotencyRow: IdempotencyRow;
  IdempotencyStore: IdempotencyStore;
  InputSchema: InputSchema;
  JsonObject: JsonObject;
  JsonRpcMessage: JsonRpcMessage;
  JsonSchema: JsonSchema;
  Level: Level;
  McpHandler: McpHandler;
  McpHandlerOptions: McpHandlerOptions;
  McpTool: McpTool;
  Observation: Observation;
  Operation: Operation;
  OperationContext: OperationContext;
  OperationSpec: OperationSpec<InputSchema, readonly AnyOutput[], AnyDefinedError>;
  OutputSchema: OutputSchema;
  Plan: Plan<unknown>;
  QueryField: QueryField;
  QueryLimits: QueryLimits;
  QueryRegistry: QueryRegistry;
  ReasonText: ReasonText;
  Reconciled: Reconciled<unknown>;
  Reconciliation: Reconciliation<unknown, unknown, CoreFailure>;
  Relation: Relation;
  ReportOutput: ReportOutput;
  Request: Request;
  RequestContext: RequestContext;
  StepLike: StepLike;
  StreamOutput: StreamOutput;
  Tool: Tool;
  ToolOptions: ToolOptions;
  ToolSpec: ToolSpec;
  Validator: Validator<unknown>;
  ValueType: ValueType;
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
