/**
 * The building blocks of the wire declarations. Every check states its predicate and its JSON Schema keyword in one
 * place, so the decoder and the generated schema cannot say two things. A decoder of these declarations rejects unknown
 * members with the parse option `onExcessProperty: "error"`; an object that JSON Schema leaves open is `open`, which
 * takes any member under that option too.
 */
import { Result, Schema, type SchemaAST } from "effect";
import { isJson, isJsonObject, type Json, type JsonObject } from "../json.ts";

/** A check whose JSON Schema keyword is exactly its predicate. */
const keyword = <T>(
  fragment: JsonObject,
  predicate: (value: T) => boolean,
  expected: string,
): SchemaAST.Filter<T> =>
  Schema.makeFilter<T>(predicate, { expected, toJsonSchema: () => ({ ...fragment }) });

/** Any JSON value, the schema `{}`. */
// unchecked-cast: the check is `isJson`, a type guard: only a JSON value passes
export const json = Schema.Unknown.check(keyword({}, isJson, "a JSON value")) as Schema.Codec<Json>;

/** A JSON number is finite. */
export const number = Schema.Finite;

/** Any whole number, as JSON Schema's `integer` has it: 1e300 passes. */
export const integer = number.check(keyword({ type: "integer" }, Number.isInteger, "an integer"));

// `count` and `text` make a new schema at each call: a published definition is one node, so a definition that shared its
// node with a use written inline would turn that use into a reference to it.

/** An integer of at least 0. */
export const count = () => integer.check(Schema.isGreaterThanOrEqualTo(0));

/** An integer of at least 1. */
export const positive = integer.check(Schema.isGreaterThanOrEqualTo(1));

/** A string that is not empty. */
export const text = () => Schema.String.check(Schema.isMinLength(1));

/** A string the pattern matches, read with the `u` flag. */
export const matching = (pattern: RegExp) => Schema.String.check(Schema.isPattern(pattern));

/** An object with at least `minimum` members; a value that is no object passes. */
export const minProperties = <T>(minimum: number): SchemaAST.Filter<T> =>
  keyword(
    { minProperties: minimum },
    (value: T) => !isJsonObject(value) || Object.keys(value).length >= minimum,
    `an object with at least ${minimum} member`,
  );

/** The member names a `patternProperties` keyword selects. */
export const patternKey = <Name extends string = string>(pattern: RegExp) =>
  Schema.String.pipe(
    Schema.refine((name: string): name is Name => pattern.test(name), {
      expected: `a member name matching ${pattern.source}`,
      toJsonSchema: () => ({ pattern: pattern.source }),
    }),
  );

const extensionName = patternKey<`x-${string}`>(/^x-[a-z][a-z0-9-]*$/u);

/** A closed object that also takes any `x-` member, of any JSON value. */
export const extensible = <const F extends Schema.Struct.Fields>(fields: F) =>
  Schema.StructWithRest(Schema.Struct(fields), [Schema.Record(extensionName, json)]);

/**
 * An object that leaves its other members open: the shape an `if`, a `then`, a `not` or a branch constrains. Its type
 * holds the named members only, so that intersecting it with a closed shape opens nothing.
 */
export const open = <const F extends Schema.Struct.Fields>(fields: F) => {
  const schema: Schema.Schema<unknown> = Schema.StructWithRest(Schema.Struct(fields), [
    Schema.Record(Schema.String, Schema.Unknown),
  ]);
  // unchecked-cast: the fields given are declarations of types alone, so the encoded form is the type
  return schema as Schema.Codec<Schema.Struct.Type<F>>;
};

/** The decoder of a schema a check holds, with unknown members as errors. */
const strict = (schema: Schema.Codec<unknown>) => {
  const decode = Schema.decodeUnknownResult(schema);
  return (value: unknown, options: SchemaAST.ParseOptions) =>
    decode(value, { ...options, onExcessProperty: "error" });
};

/** `not`: the value must not have the shape. */
export const not = <T>(schema: Schema.Codec<unknown>, expected: string): SchemaAST.Filter<T> => {
  const decode = strict(schema);
  return Schema.makeFilter<T>(
    (value, _ast, options) => (Result.isSuccess(decode(value, options)) ? expected : undefined),
    {
      representation: { id: "atip/not", payload: null, schemas: [schema.ast] },
      toJsonSchema: ({ schemas }) => ({ not: schemas[0] }),
    },
  );
};

/** `allOf`: the value has every shape; the problem is the one of the first shape it lacks. */
export const allOf = <T>(...schemas: ReadonlyArray<Schema.Codec<unknown>>): SchemaAST.Filter<T> => {
  const decoders = schemas.map(strict);
  return Schema.makeFilter<T>(
    (value, _ast, options) => {
      for (const decode of decoders) {
        const result = decode(value, options);
        if (Result.isFailure(result)) return result.failure.issue;
      }
      return undefined;
    },
    {
      representation: { id: "atip/allOf", payload: null, schemas: schemas.map((s) => s.ast) },
      toJsonSchema: ({ schemas: compiled }) => ({ allOf: [...compiled] }),
    },
  );
};

/** `if` and `then`: a value of the shape `condition` also has the shape `consequence`. */
export const ifThen = <T>(
  condition: Schema.Codec<unknown>,
  consequence: Schema.Codec<unknown>,
): SchemaAST.Filter<T> => {
  const applies = strict(condition);
  const decode = strict(consequence);
  return Schema.makeFilter<T>(
    (value, _ast, options) => {
      if (Result.isFailure(applies(value, options))) return undefined;
      const result = decode(value, options);
      return Result.isFailure(result) ? result.failure.issue : undefined;
    },
    {
      representation: {
        id: "atip/ifThen",
        payload: null,
        schemas: [condition.ast, consequence.ast],
      },
      toJsonSchema: ({ schemas }) =>
        Object.fromEntries(
          new Map<string, unknown>([
            ["if", schemas[0]],
            ["then", schemas[1]],
          ]),
        ),
    },
  );
};
