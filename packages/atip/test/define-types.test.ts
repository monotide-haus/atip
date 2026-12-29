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
import { jsonArgument as zodJson, reserved } from "../src/zod.ts";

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
const Unknown = defineError({
  code: "START_RECONCILIATION_REQUIRED",
  meaning: "Nothing says whether it started",
  fix: "Look for it",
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
  defineOperation(spec, ({ input }) =>
    input.number === 1 ? Effect.succeed({ name: "Ada" }) : Declared.fail({ message: "no member" }),
  );
  defineOperation(spec, () => CoreErrors.UNVERIFIABLE.fail({ message: "nothing to examine" }));
  // @ts-expect-error an undeclared error is not in the handler's error channel
  // @effect-diagnostics-next-line missingEffectError:off (the same error as the line above expects)
  defineOperation(spec, () => Undeclared.fail({ message: "no team" }));
  // @ts-expect-error the data follows the output schema
  defineOperation(spec, () => Effect.succeed({ title: "Ada" }));
  // @ts-expect-error the arguments are the input's output type
  defineOperation(spec, ({ input }) => Effect.succeed({ name: input.team }));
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

test("what an operation is given is one object: a handler of positional arguments does not compile", () => {
  const prune = {
    ...spec,
    operation: "prune",
    effect: "destructive",
    idempotency: "replay-safe",
    input: z.object({
      number: z.int().describe("Which"),
      commit: reserved.commit,
      planDigest: reserved.planDigest,
    }),
  } as const;
  const keyed = {
    ...spec,
    operation: "start",
    effect: "write",
    idempotency: "appends",
    input: z.object({
      number: z.int().describe("Which"),
      idempotencyKey: reserved.idempotencyKey,
    }),
  } as const;
  const inspect = () => ({ operation: "show", arguments: {} });
  const ada = Effect.succeed({ name: "Ada" });
  const plan = { data: { name: "Ada" }, effects: [] };

  defineOperation(spec, ({ call, input }) => {
    const [number, caller]: [number, string | undefined] = [input.number, call.caller];
    return Effect.succeed({ name: `${caller} ${number}` });
  });
  // @ts-expect-error a handler takes one object, not the arguments and a context
  defineOperation(spec, (_input, _call) => ada);
  // @ts-expect-error the arguments are under input
  defineOperation(spec, (args) => Effect.succeed({ name: String(args.number) }));

  defineOperation(prune, {
    plan: ({ input }) => Effect.succeed({ ...plan, effects: [{ number: input.number }] }),
    commit: ({ call, input, plan: previewed }) =>
      Effect.succeed({ name: `${call.operation} ${input.number} ${previewed.data.name}` }),
  });
  // @ts-expect-error plan takes one object
  defineOperation(prune, { plan: (_input, _call) => Effect.succeed(plan), commit: () => ada });
  // @ts-expect-error commit takes one object
  defineOperation(prune, { plan: () => Effect.succeed(plan), commit: (_input, _plan) => ada });

  const pending = Effect.succeed({ outcome: "unknown" } as const);
  defineOperation(
    {
      ...keyed,
      context: ({ call, input }) => Effect.succeed({ of: `${call.binding} ${input.number}` }),
      resolve: ({ call, input }) => Effect.succeed({ ...input, number: call.operation.length }),
      reconciliation: {
        error: Unknown,
        inspect,
        reconcile: ({ call, input }) =>
          input.number === 1 && call.caller === undefined ? pending : pending,
      },
    },
    () => ada,
  );
  defineOperation(
    {
      ...keyed,
      reconciliation: {
        error: Unknown,
        inspect,
        // @ts-expect-error a reconciler takes one object
        reconcile: (_input, _call) => pending,
      },
    },
    () => ada,
  );
  const reconciliation = { error: Unknown, inspect };
  defineOperation(
    {
      ...keyed,
      reconciliation,
      // @ts-expect-error a context resolver takes one object
      context: (_input, _call) => Effect.succeed({}),
    },
    () => ada,
  );
  defineOperation(
    {
      ...keyed,
      reconciliation,
      // @ts-expect-error resolve takes one object
      resolve: (_input, _call) => Effect.succeed({}),
    },
    () => ada,
  );
  expect(true).toBe(true);
});

test("handlers of Effect Schema operations are typed by the declaration", () => {
  defineOperation(effectSpec, ({ input }) =>
    input.number + input.limit === 1
      ? Effect.succeed({ name: "Ada", joined: "2024" })
      : Declared.fail({ message: "no member" }),
  );
  // @ts-expect-error the data is the output's encoded form: joined is the string on the wire
  defineOperation(effectSpec, () => Effect.succeed({ name: "Ada", joined: 2024 }));
  // @ts-expect-error the arguments are the input's decoded type
  defineOperation(effectSpec, ({ input }) => Effect.succeed({ name: input.team, joined: "2024" }));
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
    ({ input }) => {
      const at: Date = input.spec.at;
      const n: bigint | undefined = input.rest?.n;
      // @ts-expect-error the member is the decoded Date, not the string on the wire
      const wire: string = input.spec.at;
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
    ({ input }) => {
      const at: Date = input.spec.at;
      // @ts-expect-error a handler typed for another shape
      const other: string = input.spec.name;
      return Effect.succeed({ at: at.toISOString(), other });
    },
  );
  // a hand-written domain stays plain JSON
  defineOperation(
    { ...nested, input: z.object({ spec: zodJson({ type: "object" }) }) },
    ({ input }) => {
      // @ts-expect-error any JSON value, not an object of the domain's shape
      const at: { at: string } = input.spec;
      return Effect.succeed({ at });
    },
  );
  defineOperation(
    { ...nested, input: Schema.Struct({ spec: effectJson({ type: "object" }) }) },
    ({ input }) => {
      // @ts-expect-error any JSON value, not an object of the domain's shape
      const at: { at: string } = input.spec;
      return Effect.succeed({ at });
    },
  );
  expect(true).toBe(true);
});
