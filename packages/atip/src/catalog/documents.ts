/**
 * The documents of the catalog (ATIP-0022) as `schema` answers them: JSON objects, with the members this package writes
 * typed.
 */
import type { Binding, Level } from "../catalog.ts";
import type { QueryRegistry } from "../collection.ts";
import type { FieldsDeclaration } from "../fields.ts";
import type { JsonObject, JsonSchema } from "../json.ts";
import type { ArgumentDocument, Constraint, Effect_, Idempotency } from "../operation.ts";
import type { ArgumentEntry } from "../schemas.ts";

/** One output of an operation document (ATIP-0022 5.3); a report has no `kind`. */
export type OutputDocument = JsonObject & {
  readonly kind?: "report" | "stream" | "artifact";
  readonly schemaRef: string;
  readonly eventRef?: string;
  readonly mediaType?: string;
  readonly schemaVersion?: string;
  readonly when?: string;
  readonly batch?: boolean;
  readonly fields?: FieldsDeclaration;
};

/** The `input` of an operation document (ATIP-0022 5.1). */
export type InputLimits = JsonObject & {
  readonly maxBytes: number;
  readonly batch?: boolean;
  readonly maxItems?: number;
};

/** An operation document (ATIP-0022 5). */
export type OperationDocument = JsonObject & {
  readonly kind: "operation";
  readonly operation: string;
  readonly summary: string;
  readonly effect: Effect_;
  readonly on?: "collection" | "item";
  readonly idempotency?: Idempotency;
  readonly effectNote?: string;
  readonly async?: { readonly monitor: string };
  readonly planMemory?: { readonly directory?: string };
  readonly arguments?: ReadonlyArray<ArgumentEntry>;
  readonly constraints?: ReadonlyArray<Constraint>;
  readonly validators?: ReadonlyArray<{
    readonly arguments: ReadonlyArray<string>;
    readonly code: string;
    readonly description: string;
  }>;
  readonly errors?: ReadonlyArray<string>;
  readonly outputs: ReadonlyArray<OutputDocument>;
  readonly input: InputLimits;
  readonly examples: ReadonlyArray<JsonObject>;
};

/** The derived `Input` schema of an operation (ATIP-0019 3.1). */
export type InputDocument = JsonObject & {
  readonly type: "object";
  readonly additionalProperties: false;
  readonly properties: Readonly<Record<string, JsonObject>>;
  readonly required?: ReadonlyArray<string>;
};

/** The `schemas` answer of an operation (ATIP-0022 6). */
export type SchemasDocument = JsonObject & {
  readonly kind: "schemas";
  readonly operation: string;
  readonly schemas: Readonly<Record<string, JsonSchema>> & { readonly Input: InputDocument };
  /** One list per validator: input documents it refuses. */
  readonly rejects?: ReadonlyArray<ReadonlyArray<JsonObject>>;
};

/** One operation as the tree and a collection document list it (ATIP-0022 3.1). */
export type TreeEntry = JsonObject & {
  readonly operation: string;
  readonly summary: string;
  readonly effect: Effect_;
  readonly on?: "collection" | "item";
};

/** A collection as the tree lists it (ATIP-0022 3.1, 4.1). */
export type CollectionSummary = JsonObject & {
  readonly collection: string;
  readonly summary: string;
  readonly parent?: string;
  readonly singleton?: true;
  readonly singular?: string;
  /** A reference to the item's schema. */
  readonly item?: string;
  readonly query?: QueryRegistry;
};

/** A collection document (ATIP-0022 4.1). */
export type CollectionDocument = CollectionSummary & {
  readonly kind: "collection";
  readonly guides?: ReadonlyArray<string>;
  readonly operations: ReadonlyArray<TreeEntry>;
};

/** A group of collections as the tree lists it (ATIP-0022 3.1). */
export type CollectionGroup = {
  readonly group: string;
  readonly summary: string;
  readonly collections: ReadonlyArray<string>;
};

/** A verb of the tool's own as the tree declares it (ATIP-0022 3.1). */
export type DeclaredVerb = {
  readonly verb: string;
  /** The listed verb whose handling is nearest (ATIP-0018 1.5, 1.6). */
  readonly like: string;
  readonly meaning: string;
  /** What a listed verb would lose. */
  readonly why: string;
};

/** The tree (ATIP-0022 3.1). */
export type TreeDocument = JsonObject & {
  readonly kind: "tree";
  readonly binding: Binding;
  readonly level: Level;
  readonly surface: string;
  readonly arguments?: ReadonlyArray<ArgumentDocument>;
  readonly collections?: ReadonlyArray<CollectionSummary>;
  readonly groups?: ReadonlyArray<CollectionGroup>;
  readonly verbs?: ReadonlyArray<DeclaredVerb>;
  readonly operations: ReadonlyArray<TreeEntry>;
};
