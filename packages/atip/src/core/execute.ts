/**
 * A validated request run: the handler, or preview and commit with the notes of the plans shown (ATIP-0024 1.1 step 4, ATIP-0041 1).
 */
import { Effect, Result } from "effect";
import { type Catalog, type CatalogOperation, definitionOf, operationOf } from "../catalog.ts";
import {
  type AnswerEnvelope,
  type Core,
  type FailureEnvelope,
  failureEnvelope,
  failureOf,
  schemaVersionOf,
  type SuccessEnvelope,
  type Validated,
} from "../core.ts";
import { planPayload } from "../idempotency.ts";
import { isJsonObject, isString, type JsonObject, omitKeys, sortedJson } from "../json.ts";
import {
  Answer,
  destructiveHandlerOf,
  type OperationContext,
  singleHandlerOf,
} from "../operation.ts";
import { planDigest, sha256Hex } from "../plan.ts";
import type { PlanStore } from "../plan-memory.ts";
import { answerOf, type Outcome, refusal } from "./answer.ts";
import { type ActiveHost, asked, type StoreBroke } from "./services.ts";
import { reportDefect, run } from "./user-code.ts";

/**
 * How a run leaves its idempotency key (ATIP-0043 1): `settle` (an answer: a success, or a failure that ran), `release`
 * (nothing happened: a refusal, ATIP-0008 2, or a defect before the code that makes the effect was entered) or `unknown`
 * (the code that makes the effect, the handler or a destructive operation's `commit`, broke after it was entered, or
 * failed with a code the operation does not declare, so the work may have started: step 5).
 */
export type Finish = "settle" | "release" | "unknown";

/** The answer of a run and how it leaves its key. */
export interface Ran {
  readonly envelope: AnswerEnvelope;
  readonly finish: Finish;
}

const withoutCommit = (echo: JsonObject): JsonObject =>
  Object.fromEntries(
    Object.entries(echo).filter(([name]) => name !== "commit" && name !== "planDigest"),
  );

/** The note of the plan shown to the party of a request: where it is kept and under which key. */
interface Note<R> {
  readonly notes: PlanStore<R>;
  readonly key: string;
}

/**
 * The note of a request (ATIP-0041 1.6): none for an operation that remembers no plan, and none without a party the
 * embedder names. It is scoped to the tool, the operation, the context, the caller, the party and what determines the plan.
 */
const noteOf = <R, RHost>(
  core: Core<R>,
  catalog: Catalog<R>,
  host: ActiveHost<RHost>,
  id: string,
  validated: Validated,
  context: OperationContext<unknown>,
): Note<R | RHost> | undefined => {
  const declaration = operationOf(core.catalog, id);
  if (declaration.document.planMemory === undefined) return undefined;
  const { plans, session } = host;
  if (session === undefined || session === "") return undefined;
  const notes: PlanStore<R | RHost> | undefined = plans ?? core.plans;
  if (notes === undefined) return undefined;
  const scope = JSON.stringify([
    catalog.tool,
    id,
    context.context === undefined ? null : sortedJson(context.context),
    context.caller ?? null,
    session,
    planPayload(declaration, validated),
  ]);
  return { notes, key: sha256Hex(new TextEncoder().encode(scope)) };
};

/**
 * The answer of a successful preview once its plan is the party's note: its commit step leaves `planDigest` out, and
 * where the party is not shown it (`hidden`) so does its data. A request with `cursor` changes no note, so it does that
 * only when the note holds this plan already. A store that cannot leaves the answer whole.
 */
const remembered = Effect.fnUntraced(function* <R, RHost>(
  host: ActiveHost<RHost>,
  note: Note<R>,
  digest: string,
  cursor: unknown,
  envelope: SuccessEnvelope,
  hidden: boolean,
): Effect.fn.Return<SuccessEnvelope, never, R | RHost> {
  const held = yield* asked(NOTE_NOT_READ, () =>
    cursor === undefined
      ? Effect.as(note.notes.write(note.key, digest), digest)
      : note.notes.read(note.key),
  ).pipe(
    Effect.catchTag("StoreBroke", ({ cause }) => Effect.as(reportDefect(host, cause), undefined)),
  );
  if (held !== digest) return envelope;
  const { data, meta } = envelope;
  // a preview's first step is its commit step (ATIP-0041 1.1)
  const [step, ...rest] = meta.next ?? [];
  if (step === undefined) return envelope;
  const { planDigest: _digest, ...args } = step.arguments;
  return {
    ...envelope,
    ...(hidden && isJsonObject(data) ? { data: omitKeys(data, ["planDigest"]) } : {}),
    meta: { ...meta, next: [{ ...step, arguments: args }, ...rest] },
  };
});

/** What an `INTERNAL` answer says when the store of notes failed before this request ran anything. */
const NOTE_NOT_READ = "the shown plan could not be looked up; this request started nothing";

/**
 * Runs a validated request: preview and commit, the handler (ATIP-0024 1.1 step 4). A caller that leaves interrupts it
 * until the code that makes the effect is entered, which then runs to its end.
 */
export const execute = Effect.fnUntraced(function* <R, RHost>(
  core: Core<R>,
  catalog: Catalog<R>,
  host: ActiveHost<RHost>,
  operation: CatalogOperation<R>,
  validated: Validated,
  context: OperationContext<unknown>,
): Effect.fn.Return<Ran, never, R | RHost> {
  const { interruptible, planDigestHidden } = host;
  // for a caller that left already, nothing starts
  yield* interruptible(Effect.void);
  const definition = definitionOf(operation);
  const id: string = definition.spec.operation;
  const { values } = validated;
  /** The answer of `outcome`, and how it leaves the key; `defect` is how a defect of this code leaves it. */
  const ran = (outcome: Outcome<unknown>, defect: Finish): Ran => {
    const envelope = answerOf(core, catalog, operation, validated, outcome);
    if (outcome.kind === "failure" && outcome.defect) return { envelope, finish: defect };
    return { envelope, finish: refusal(envelope) ? "release" : "settle" };
  };
  if (definition.spec.effect !== "destructive") {
    const handler = singleHandlerOf(definition);
    return ran(
      yield* run(
        core,
        host,
        context,
        () => handler({ call: context, input: values }),
        definition.spec.effect === "write",
      ),
      "unknown",
    );
  }
  const halves = destructiveHandlerOf(definition);
  const preview = withoutCommit(validated.echo);
  // the first page of a new plan: the cursor of the plan that is gone resumes nothing (ATIP-0041 1.3)
  const first = Object.fromEntries(Object.entries(preview).filter(([name]) => name !== "cursor"));
  const commit = values["commit"] === true;
  const given = isString(values["planDigest"]) ? values["planDigest"] : undefined;
  // the party is not shown a digest, unless it sent one all the same (ATIP-0041 1.7)
  const hidden = planDigestHidden === true && operation.document.planMemory !== undefined;
  const unnamed = hidden && given === undefined;
  /** A refusal of the commit that leads to a new preview. */
  const again = (
    code: "PLAN_STALE" | "INPUT_INVALID",
    message: string,
    field = unnamed ? "/commit" : "/planDigest",
  ): Ran => {
    const text = unnamed ? "preview again" : "preview again for a new digest";
    const failure = failureOf(code, {
      message,
      ...(code === "INPUT_INVALID" ? { reason: "CONSTRAINT" } : {}),
      field,
      hint: { text, operation: id, arguments: first },
    });
    return {
      envelope: failureEnvelope(core, id, schemaVersionOf(operation), failure, {
        next: [{ operation: id, arguments: first, reason: text }],
      }),
      finish: "release",
    };
  };
  const nothingShown = (): Ran =>
    again(
      "INPUT_INVALID",
      unnamed
        ? "commit needs a preview that was shown to you"
        : "commit without planDigest needs a preview that was shown to you",
    );
  /** The answer when the store of notes failed: nothing was started. */
  const unread = (broke: StoreBroke) =>
    Effect.map(storeFailure(core, host, operation, broke), (envelope): Ran => ({
      envelope,
      finish: "release",
    }));
  const note = noteOf(core, catalog, host, id, validated, context);
  let shown = given;
  // only an operation that remembers plans passes its constraints with a commit and no digest
  if (commit && given === undefined) {
    if (note === undefined) return nothingShown();
    // failure-policy: a store that cannot be read is answered below as `unread`, its cause reported
    const read = yield* Effect.result(asked(NOTE_NOT_READ, () => note.notes.read(note.key)));
    if (Result.isFailure(read)) return yield* unread(read.failure);
    shown = read.success;
    if (shown === undefined) return nothingShown();
  }
  // the plan makes no effect (ATIP-0008 2): a defect in it changed nothing
  const planned = yield* run(core, host, context, () =>
    halves.plan({ call: context, input: values }),
  );
  if (planned.kind === "failure") return ran(planned, "release");
  const plan = planned.value;
  // the key determines no effect, so a preview without it covers the commit that carries it (ATIP-0041 1.2)
  const { idempotencyKey: _key, ...inputs } = preview;
  const digest =
    plan.digest ??
    planDigest({ operation: id, arguments: inputs, effects: plan.effects, data: plan.data });
  if (!commit) {
    const previewed = ran(
      {
        kind: "data",
        value: new Answer(
          { ...plan.data, committed: false, planDigest: digest, effects: plan.effects },
          {
            next: [
              {
                operation: id,
                arguments: { ...preview, commit: true, planDigest: digest },
                reason: "carry out exactly this plan",
              },
            ],
          },
        ),
      },
      "release",
    );
    if (note === undefined || !previewed.envelope.ok) return previewed;
    return {
      ...previewed,
      envelope: yield* remembered(host, note, digest, values["cursor"], previewed.envelope, hidden),
    };
  }
  if (shown !== digest)
    return again(
      "PLAN_STALE",
      plan.staleMessage ?? "the plan changed since the preview; nothing was changed",
      // a digest from the note has no argument to name (ATIP-0041 1.6)
      given === undefined ? "/commit" : "/planDigest",
    );
  if (note !== undefined) {
    // the note is taken as the work begins, in one step, so that two commits cannot use one preview
    // failure-policy: a store that cannot give the note up is answered below as `unread`, its cause reported
    const taken = yield* Effect.result(asked(NOTE_NOT_READ, () => note.notes.take(note.key)));
    if (Result.isFailure(taken)) return yield* unread(taken.failure);
    // for a caller that left meanwhile the commit does not start: its repeat, without a digest, previews again
    yield* interruptible(Effect.void);
    if (given === undefined && taken.success !== digest) return nothingShown();
  }
  const committed = yield* run(
    core,
    host,
    context,
    () => halves.commit({ call: context, input: values, plan }),
    true,
  );
  if (committed.kind === "failure") return ran(committed, "unknown");
  return ran({ kind: "data", value: committedReport(plan.data, committed.value) }, "unknown");
});

/** A report as an object to spread; what is none adds no member. */
const spreadable = (report: unknown): object =>
  typeof report === "object" && report !== null ? report : {};

/** A destructive operation's report after its commit: the plan's data, `committed: true`, and what the commit answered. */
export const committedReport = (planned: unknown, value: unknown): Answer<unknown> => {
  const result = value instanceof Answer ? value : new Answer(value, {});
  const data: unknown = result.data;
  return new Answer(
    { ...spreadable(planned), committed: true, ...spreadable(data) },
    result.extras,
  );
};

/** The answer when a store gave none: its cause may quote a query and goes to the `defect` hook alone. */
export const storeFailure = Effect.fnUntraced(function* <R, RHost>(
  core: Core<R>,
  host: ActiveHost<RHost>,
  operation: CatalogOperation<R>,
  { cause, message }: StoreBroke,
): Effect.fn.Return<FailureEnvelope, never, RHost> {
  yield* reportDefect(host, cause);
  const id = operation.document.operation;
  const failure = failureOf("INTERNAL", { message });
  return failureEnvelope(core, id, schemaVersionOf(operation), failure);
});
