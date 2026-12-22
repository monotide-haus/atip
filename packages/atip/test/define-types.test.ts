/**
 * The types `defineOperation` gives a handler, checked by `bun run typecheck`: every `@ts-expect-error` line must be an
 * error. The handler's arguments come from the input (zod's output type, Effect Schema's `Type`), its result from the
 * output schema (zod's output type, Effect Schema's `Encoded`), its error channel from the declared errors and the core
 * codes.
 */
import { expect, test } from "bun:test";
import { Effect, Schema } from "effect";
import { z } from "zod";
import { jsonArgument as effectJson } from "../src/effect.ts";
import { CoreErrors, defineError, defineOperation, report } from "../src/index.ts";
import { jsonArgument as zodJson } from "../src/zod.ts";

const Declared = defineError({
  code: "MEMBER_NOT_FOUND",
  meaning: "No member",
  fix: "List the members",
});
const Undeclared = defineError({
  code: "TEAM_NOT_FOUND",
  meaning: "No team",
  fix: "Check the team",
});

const spec = {
  operation: "members.get",
  summary: "Show a member",
  effect: "read",
  input: z.object({ number: z.int().describe("The number") }),
  outputs: [report("Member", z.object({ name: z.string() }))],
  errors: [Declared],
  examples: [{ number: 1 }],
} as const;

test("handlers are typed by the declaration", () => {
  defineOperation(spec, (args) =>
    args.number === 1 ? Effect.succeed({ name: "Ada" }) : Declared.fail({ message: "no member" }),
  );
  defineOperation(spec, () => CoreErrors.UNVERIFIABLE.fail({ message: "nothing to examine" }));
  // @ts-expect-error an undeclared error is not in the handler's error channel
  defineOperation(spec, () => Undeclared.fail({ message: "no team" }));
  // @ts-expect-error the data follows the output schema
  defineOperation(spec, () => Effect.succeed({ title: "Ada" }));
  // @ts-expect-error the arguments are the input's output type
  defineOperation(spec, (args) => Effect.succeed({ name: args.team }));
  expect(true).toBe(true);
});

const effectSpec = {
  operation: "members.get",
  summary: "Show a member",
  effect: "read",
  input: Schema.Struct({
    number: Schema.Int.annotate({ description: "The number" }),
    limit: Schema.Int.pipe(Schema.withDecodingDefaultKey(Effect.succeed(50))).annotate({
      description: "At most",
    }),
  }),
  outputs: [
    report("Member", Schema.Struct({ name: Schema.String, joined: Schema.NumberFromString })),
  ],
  errors: [Declared],
  examples: [{ number: 1 }],
} as const;

test("handlers of Effect Schema operations are typed by the declaration", () => {
  defineOperation(effectSpec, (args) =>
    args.number + args.limit === 1
      ? Effect.succeed({ name: "Ada", joined: "2024" })
      : Declared.fail({ message: "no member" }),
  );
  // @ts-expect-error the data is the output's encoded form: joined is the string on the wire
  defineOperation(effectSpec, () => Effect.succeed({ name: "Ada", joined: 2024 }));
  // @ts-expect-error the arguments are the input's decoded type
  defineOperation(effectSpec, (args) => Effect.succeed({ name: args.team, joined: "2024" }));
  // @ts-expect-error cli is typed in Effect's annotations: a position is a number
  Schema.String.annotate({ cli: { position: "first" } });
  expect(true).toBe(true);
});

test("a jsonArgument of a schema types the handler by the schema's decoded type", () => {
  const nested = {
    operation: "deploy",
    summary: "Deploy",
    effect: "read",
    outputs: [report("Done", { type: "object" })],
    examples: [{ spec: { at: "2026-01-02" } }],
  } as const;
  defineOperation(
    {
      ...nested,
      input: Schema.Struct({
        spec: effectJson(Schema.Struct({ at: Schema.Date })).annotate({ description: "What" }),
        rest: Schema.optionalKey(effectJson(Schema.Struct({ n: Schema.BigInt }))),
      }),
    },
    (args) => {
      const at: Date = args.spec.at;
      const n: bigint | undefined = args.rest?.n;
      // @ts-expect-error the member is the decoded Date, not the string on the wire
      const wire: string = args.spec.at;
      return Effect.succeed({ at: at.toISOString(), n: String(n), wire });
    },
  );
  defineOperation(
    {
      ...nested,
      input: z.object({
        spec: zodJson(z.object({ at: z.iso.date().transform((text) => new Date(text)) })).meta({
          description: "What",
        }),
      }),
    },
    (args) => {
      const at: Date = args.spec.at;
      // @ts-expect-error a handler typed for another shape
      const other: string = args.spec.name;
      return Effect.succeed({ at: at.toISOString(), other });
    },
  );
  // a hand-written domain stays plain JSON
  defineOperation({ ...nested, input: z.object({ spec: zodJson({ type: "object" }) }) }, (args) => {
    // @ts-expect-error any JSON value, not an object of the domain's shape
    const at: { at: string } = args.spec;
    return Effect.succeed({ at });
  });
  defineOperation(
    { ...nested, input: Schema.Struct({ spec: effectJson({ type: "object" }) }) },
    (args) => {
      // @ts-expect-error any JSON value, not an object of the domain's shape
      const at: { at: string } = args.spec;
      return Effect.succeed({ at });
    },
  );
  expect(true).toBe(true);
});
