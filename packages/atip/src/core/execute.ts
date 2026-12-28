/**
 * A validated request run: the handler, or preview and commit with the notes of the plans shown (ATIP-0024 1.1 step 4, ATIP-0041 1).
 */
import type { Catalog, CatalogOperation } from "../catalog.ts";
import {
  type Core,
  type Envelope,
  failureEnvelope,
  failureOf,
  schemaVersionOf,
  type Validated,
} from "../core.ts";
import { answerOf, type Outcome, refusal } from "./answer.ts";
import { hosts, reportDefect, run } from "./user-code.ts";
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
import type { PlanStore } from "../plan-memory.ts";
import { planDigest, sha256Hex } from "../plan.ts";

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
  readonly store: PlanStore;
  readonly key: string;
}

/**
 * The note of a request (ATIP-0041 1.6): none for an operation that remembers no plan, and none without a party the
 * embedder names. It is scoped to the tool, the operation, the context, the caller, the party and what determines the plan.
 */
const noteOf = (
  core: Core,
  catalog: Catalog,
  id: string,
  validated: Validated,
  context: OperationContext<unknown>,
): Note | undefined => {
  const declaration = core.catalog.operations.get(id) as CatalogOperation;
  if (declaration.document["planMemory"] === undefined) return undefined;
  const host = hosts.get(context);
  const store = host?.plans ?? core.plans;
  if (store === undefined || host?.session === undefined || host.session === "") return undefined;
  const scope = JSON.stringify([
    catalog.tool,
    id,
    context.context === undefined ? null : sortedJson(context.context),
    context.caller ?? null,
    host.session,
    planPayload(declaration, validated),
  ]);
  return { store, key: sha256Hex(new TextEncoder().encode(scope)) };
};

/**
 * The answer of a successful preview once its plan is the party's note: its commit step leaves `planDigest` out, and
 * where the party is not shown it (`hidden`) so does its data. A request with `cursor` changes no note, so it does that
 * only when the note holds this plan already. A store that cannot leaves the answer whole.
 */
const remembered = async (
  note: Note,
  digest: string,
  cursor: unknown,
  envelope: Envelope,
  context: OperationContext<unknown>,
  hidden: boolean,
): Promise<Envelope> => {
  try {
    if (cursor === undefined) await note.store.write(note.key, digest);
    else if ((await note.store.read(note.key)) !== digest) return envelope;
  } catch (error) {
    reportDefect(hosts.get(context)?.defect, error);
    return envelope;
  }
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
};

/** What an `INTERNAL` answer says when the store of notes failed before this request ran anything. */
const NOTE_NOT_READ = "the shown plan could not be looked up; this request started nothing";

/** Runs a validated request: preview and commit, the handler (ATIP-0024 1.1 step 4). */
export const execute = async (
  core: Core,
  catalog: Catalog,
  operation: CatalogOperation,
  validated: Validated,
  context: OperationContext<unknown>,
): Promise<Ran> => {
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
      await run(core, context, () =>
        (definition.handler as Handler<unknown, unknown, unknown, unknown>)(values, context),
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
    hosts.get(context)?.planDigestHidden === true && operation.document["planMemory"] !== undefined;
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
  const note = noteOf(core, catalog, id, validated, context);
  let shown = given;
  // only an operation that remembers plans passes its constraints with a commit and no digest
  if (commit && given === undefined) {
    try {
      shown = await note?.store.read(note.key);
    } catch (error) {
      return {
        envelope: storeFailure(core, operation, context, error, NOTE_NOT_READ),
        finish: "release",
      };
    }
    if (shown === undefined) return nothingShown();
  }
  // the plan makes no effect (ATIP-0008 2): a defect in it changed nothing
  const planned = await run(core, context, () => halves.plan(values, context));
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
      envelope: await remembered(
        note,
        digest,
        values["cursor"],
        previewed.envelope,
        context,
        hidden,
      ),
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
    let taken: string | undefined;
    try {
      taken = await note.store.take(note.key);
    } catch (error) {
      return {
        envelope: storeFailure(core, operation, context, error, NOTE_NOT_READ),
        finish: "release",
      };
    }
    if (given === undefined && taken !== digest) return nothingShown();
  }
  const committed = await run(core, context, () => halves.commit(values, plan, context));
  if (committed.kind === "failure") return ran(committed, "unknown");
  return ran({ kind: "data", value: committedReport(plan.data, committed.value) }, "unknown");
};

/** A destructive operation's report after its commit: the plan's data, `committed: true`, and what the commit answered. */
export const committedReport = (planned: unknown, value: unknown): Answer<unknown> => {
  const result = value instanceof Answer ? value : new Answer(value, {});
  return new Answer(
    { ...(planned as JsonObject), committed: true, ...(result.data as JsonObject) },
    result.extras,
  );
};

/** The answer when the store threw `error`, which may quote a query and goes to the `defect` hook alone. */
export const storeFailure = (
  core: Core,
  operation: CatalogOperation,
  context: OperationContext<unknown>,
  error: unknown,
  message: string,
): Envelope => {
  reportDefect(hosts.get(context)?.defect, error);
  const id = operation.document["operation"] as string;
  const failure = failureOf("INTERNAL", { message });
  return failureEnvelope(core, id, schemaVersionOf(operation), failure);
};
