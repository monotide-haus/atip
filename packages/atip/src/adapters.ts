/**
 * Which schema library a schema is of (D51): zod's adapter or Effect Schema's, and through it an input's members.
 */
import { effectAdapter } from "./effect.ts";
import type { InputSchema, SchemaAdapter } from "./schema-adapter.ts";
import { zodAdapter } from "./zod.ts";

const ADAPTERS: ReadonlyArray<SchemaAdapter> = [zodAdapter, effectAdapter];

/** The adapter of a schema's library, or `undefined` when no library owns it (a JSON Schema as it stands). */
export const adapterOf = (schema: unknown): SchemaAdapter | undefined =>
  ADAPTERS.find((adapter) => adapter.owns(schema));

/** An input schema's library and members; throws for a schema that is no zod object or Effect struct. */
export const inputOf = (
  input: InputSchema,
): {
  readonly adapter: SchemaAdapter;
  readonly fields: ReadonlyArray<readonly [string, unknown]>;
} => {
  const adapter = adapterOf(input);
  const fields = adapter?.fields(input);
  if (adapter === undefined || fields === undefined)
    throw new Error("an operation's input is a zod object or an Effect Schema struct");
  return { adapter, fields };
};

/** The argument names of an input schema, in order. */
export const inputNames = (input: InputSchema): ReadonlyArray<string> =>
  inputOf(input).fields.map(([name]) => name);
