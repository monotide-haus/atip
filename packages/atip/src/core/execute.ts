/**
 * A validated request run: the handler, or preview and commit with the notes of the plans shown (ATIP-0024 1.1 step 4, ATIP-0041 1).
 */
import { Effect, Option, Result } from "effect";
import type { Catalog, CatalogOperation } from "../catalog.ts";
import {
  type Core,
  type Envelope,
  failureEnvelope,
  failureOf,
  schemaVersionOf,
  type Validated,
} from "../core.ts";
import { planPayload } from "../idempotency.ts";
import { type Json, type JsonObject, omitKeys, sortedJson } from "../json.ts";
import {
  Answer,
  type AnyOperation,
  type DestructiveHandler,
  type Handler,
  type OperationContext,
  type Plan,
} from "../operation.ts";
import { planDigest, sha256Hex } from "../plan.ts";
import { answerOf, type Outcome, refusal } from "./answer.ts";
import { CurrentHost, PlanNotes, type StoreFailure } from "./services.ts";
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
  readonly envelope: Envelope;
  readonly finish: Finish;
}

const withoutCommit = (echo: JsonObject): JsonObject =>
  Object.fromEntries(
    Object.entries(echo).filter(([name]) => name !== "commit" && name !== "planDigest"),
  );

/** The note of the plan shown to the party of a request: where it is kept and under which key. */
interface Note {
  readonly notes: PlanNotes["Service"];
  readonly key: string;
}

/**
 * The note of a request (ATIP-0041 1.6): none for an operation that remembers no plan, and none without a party the
 * embedder names. It is scoped to the tool, the operation, the context, the caller, the party and what determines the plan.
 */
const noteOf = Effect.fnUntraced(function* (
  core: Core,
  catalog: Catalog,
  id: string,
  validated: Validated,
  context: OperationContext<unknown>,
): Effect.fn.Return<Note | undefined> {
  const declaration = core.catalog.operations.get(id) as CatalogOperation;
  if (declaration.document["planMemory"] === undefined) return undefined;
  const { plans, session } = yield* CurrentHost;
  if (session === undefined || session === "") return undefined;
  const notes =
    plans === undefined
      ? Option.getOrUndefined(yield* Effect.serviceOption(PlanNotes))
      : PlanNotes.over(plans);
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
});

/**
 * The answer of a successful preview once its plan is the party's note: its commit step leaves `planDigest` out, and
 * where the party is not shown it (`hidden`) so does its data. A request with `cursor` changes no note, so it does that
 * only when the note holds this plan already. A store that cannot leaves the answer whole.
 */
const remembered = Effect.fnUntraced(function* (
  note: Note,
  digest: string,
  cursor: unknown,
  envelope: Envelope,
  hidden: boolean,
): Effect.fn.Return<Envelope> {
  const held = yield* (
    cursor === undefined
      ? Effect.as(note.notes.write(note.key, digest), digest)
      : note.notes.read(note.key)
  ).pipe(Effect.catchTag("StoreFailure", ({ cause }) => Effect.as(reportDefect(cause), undefined)));
  if (held !== digest) return envelope;
  const meta = envelope["meta"] as JsonObject;
  // a preview's first step is its commit step (ATIP-0041 1.1)
  const [step, ...rest] = meta["next"] as [JsonObject, ...Array<JsonObject>];
  const carried = step["arguments"] as JsonObject;
  const { planDigest: _digest, ...args } = carried;
  return {
    ...envelope,
    ...(hidden ? { data: omitKeys(envelope["data"] as JsonObject, ["planDigest"]) } : {}),
    meta: { ...meta, next: [{ ...step, arguments: args }, ...rest] },
  };
});

/** What an `INTERNAL` answer says when the store of notes failed before this request ran anything. */
const NOTE_NOT_READ = "the shown plan could not be looked up; this request started nothing";

/** Runs a validated request: preview and commit, the handler (ATIP-0024 1.1 step 4). */
export const execute = Effect.fnUntraced(function* (
  core: Core,
  catalog: Catalog,
  operation: CatalogOperation,
  validated: Validated,
  context: OperationContext<unknown>,
): Effect.fn.Return<Ran> {
  const definition = operation.definition as AnyOperation;
  const id = definition.spec.operation as string;
  const values = validated.values as Record<string, unknown>;
  /** The answer of `outcome`, and how it leaves the key; `defect` is how a defect of this code leaves it. */
  const ran = (outcome: Outcome<unknown>, defect: Finish): Ran => {
    const envelope = answerOf(core, catalog, operation, validated, outcome);
    if (outcome.kind === "failure" && outcome.defect) return { envelope, finish: defect };
    return { envelope, finish: refusal(envelope) ? "release" : "settle" };
  };
  if (definition.spec.effect !== "destructive")
    return ran(
      yield* run(core, context, () =>
        (definition.handler as Handler<unknown, unknown, unknown, unknown>)({
          call: context,
          input: values,
        }),
      ),
      "unknown",
    );
  const halves = definition.handler as DestructiveHandler<unknown, unknown, unknown>;
  const preview = withoutCommit(validated.echo);
  // the first page of a new plan: the cursor of the plan that is gone resumes nothing (ATIP-0041 1.3)
  const first = Object.fromEntries(Object.entries(preview).filter(([name]) => name !== "cursor"));
  const commit = values["commit"] === true;
  const given = values["planDigest"] as string | undefined;
  // the party is not shown a digest, unless it sent one all the same (ATIP-0041 1.7)
  const hidden =
    (yield* CurrentHost).planDigestHidden === true &&
    operation.document["planMemory"] !== undefined;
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
  const unread = (failure: StoreFailure) =>
    Effect.map(storeFailure(core, operation, failure, NOTE_NOT_READ), (envelope): Ran => ({
      envelope,
      finish: "release",
    }));
  const note = yield* noteOf(core, catalog, id, validated, context);
  let shown = given;
  // only an operation that remembers plans passes its constraints with a commit and no digest
  if (commit && given === undefined) {
    if (note === undefined) return nothingShown();
    const read = yield* Effect.result(note.notes.read(note.key));
    if (Result.isFailure(read)) return yield* unread(read.failure);
    shown = read.success;
    if (shown === undefined) return nothingShown();
  }
  // the plan makes no effect (ATIP-0008 2): a defect in it changed nothing
  const planned = yield* run(core, context, () => halves.plan({ call: context, input: values }));
  if (planned.kind === "failure") return ran(planned, "release");
  const plan = planned.value as Plan<Record<string, Json>>;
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
    if (note === undefined || previewed.envelope["ok"] !== true) return previewed;
    return {
      ...previewed,
      envelope: yield* remembered(note, digest, values["cursor"], previewed.envelope, hidden),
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
    const taken = yield* Effect.result(note.notes.take(note.key));
    if (Result.isFailure(taken)) return yield* unread(taken.failure);
    if (given === undefined && taken.success !== digest) return nothingShown();
  }
  const committed = yield* run(core, context, () =>
    halves.commit({ call: context, input: values, plan }),
  );
  if (committed.kind === "failure") return ran(committed, "unknown");
  return ran({ kind: "data", value: committedReport(plan.data, committed.value) }, "unknown");
});

/** A destructive operation's report after its commit: the plan's data, `committed: true`, and what the commit answered. */
export const committedReport = (planned: unknown, value: unknown): Answer<unknown> => {
  const result = value instanceof Answer ? value : new Answer(value, {});
  return new Answer(
    { ...(planned as JsonObject), committed: true, ...(result.data as JsonObject) },
    result.extras,
  );
};

/** The answer when a store failed: what it threw may quote a query and goes to the `defect` hook alone. */
export const storeFailure = Effect.fnUntraced(function* (
  core: Core,
  operation: CatalogOperation,
  { cause }: StoreFailure,
  message: string,
): Effect.fn.Return<Envelope> {
  yield* reportDefect(cause);
  const id = operation.document["operation"] as string;
  const failure = failureOf("INTERNAL", { message });
  return failureEnvelope(core, id, schemaVersionOf(operation), failure);
});
