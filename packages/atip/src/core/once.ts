/**
 * A run under an idempotency key (ATIP-0043 1): replay, conflict, the wait on a key in flight, reconciliation, and how a run leaves its key.
 */
import type { Catalog, CatalogOperation } from "../catalog.ts";
import {
  type Core,
  type Envelope,
  failureEnvelope,
  failureOf,
  type HeldOutcome,
  type IdempotencyStore,
  schemaVersionOf,
  type Validated,
} from "../core.ts";
import { answerOf, changesNothing, refusal } from "./answer.ts";
import { committedReport, execute, type Finish, type Ran, storeFailure } from "./execute.ts";
import { DEFECT_MESSAGE, hosts, reportDefect, run } from "./user-code.ts";
import { fingerprintOf, samePayload } from "../idempotency.ts";
import { sortedJson } from "../json.ts";
import type { AnyOperation, OperationContext, Reconciliation } from "../operation.ts";

/**
 * The idempotency key a request reserves (ATIP-0043 1): none for a request without one, of a tool without a store, or
 * for a request that changes nothing (step 7).
 */
export const keyOf = (
  core: Core,
  operation: CatalogOperation,
  validated: Validated,
): string | undefined => {
  const key = validated.key ?? validated.echo["idempotencyKey"];
  return typeof key === "string" &&
    core.idempotency !== undefined &&
    !changesNothing(operation, validated)
    ? key
    : undefined;
};

/** What an `INTERNAL` answer says when the store failed before this request ran anything. */
const KEY_NOT_READ = "the idempotency key could not be looked up; this request started nothing";

/** What it says when the store failed after the work ended. */
const KEY_NOT_WRITTEN =
  "the outcome could not be recorded under the idempotency key; whether the work was applied is unknown";

/** Marks the key of `scope` unknown. A store that cannot changes no answer: one that says so is true either way. */
const markUnknown = async (
  core: Core,
  context: OperationContext<unknown>,
  scope: string,
): Promise<void> => {
  try {
    await core.idempotency?.markUnknown(scope);
  } catch (error) {
    reportDefect(hosts.get(context)?.defect, error);
  }
};

/**
 * Finishes the key of `scope` and gives the answer of the request. When the store cannot settle it, the answer is
 * `INTERNAL`: a store may keep the row in the transaction of the work, so nobody knows whether that was applied. A
 * refusal stays true and is given. The key is then marked unknown, so that no request waits on it forever.
 */
const finishKey = async (
  core: Core,
  operation: CatalogOperation,
  context: OperationContext<unknown>,
  scope: string,
  finish: Finish,
  envelope: Envelope,
): Promise<Envelope> => {
  try {
    if (finish === "settle") await core.idempotency?.settle(scope, envelope);
    else if (finish === "release") await core.idempotency?.release(scope);
    else await markUnknown(core, context, scope);
    return envelope;
  } catch (error) {
    const failure = storeFailure(core, operation, context, error, KEY_NOT_WRITTEN);
    await markUnknown(core, context, scope);
    return finish === "settle" ? failure : envelope;
  }
};

/**
 * Runs a request whose key it holds `in-flight`, then finishes the key, whatever happens, so that no request waiting
 * on it waits forever. A refusal frees the key: nothing happened. An unknown outcome keeps the key reserved and bound
 * to its payload (ATIP-0043 1 steps 4 and 5): a repeat with another payload is refused, and one with the same payload
 * reconciles, or runs again once when the operation is `replay-safe` without a reconciliation. `nothingDone` is how a run
 * that did nothing leaves the key: `release`, or `unknown` for that second run, which says nothing of the first one
 * (step 8).
 */
const executeHeld = async (
  core: Core,
  catalog: Catalog,
  operation: CatalogOperation,
  validated: Validated,
  context: OperationContext<unknown>,
  scope: string,
  nothingDone: "release" | "unknown" = "release",
): Promise<Envelope> => {
  let ran: Ran;
  try {
    ran = await execute(core, catalog, operation, validated, context);
  } catch (defect) {
    reportDefect(hosts.get(context)?.defect, defect);
    const id = operation.document["operation"] as string;
    ran = {
      envelope: failureEnvelope(
        core,
        id,
        schemaVersionOf(operation),
        failureOf("INTERNAL", { message: DEFECT_MESSAGE }),
      ),
      finish: "unknown",
    };
  }
  const finish = ran.finish === "release" ? nothingDone : ran.finish;
  return finishKey(core, operation, context, scope, finish, ran.envelope);
};

/**
 * An answer with idempotency (ATIP-0043 1): a repeat returns the first answer, another payload under the key is refused,
 * and a repeat of a key whose first outcome is unknown reconciles or is refused. A request that changes nothing uses no
 * key (step 7).
 */
export const executeOnce = async (
  core: Core,
  catalog: Catalog,
  operation: CatalogOperation,
  validated: Validated,
  context: OperationContext<unknown>,
): Promise<Envelope> => {
  const key = keyOf(core, operation, validated);
  if (key === undefined)
    return (await execute(core, catalog, operation, validated, context)).envelope;
  // a request with a key has a store to keep it
  const store = core.idempotency as IdempotencyStore;
  const id = operation.document["operation"] as string;
  // the context joins the scope in its canonical form: one key in two contexts is two keys (ATIP-0043 1 step 1)
  const scope = JSON.stringify([
    catalog.tool,
    id,
    context.caller ?? null,
    context.context === undefined ? null : sortedJson(context.context),
    key,
  ]);
  const declaration = core.catalog.operations.get(id) as CatalogOperation;
  const fingerprint = fingerprintOf(declaration, validated);
  let hold: Awaited<ReturnType<IdempotencyStore["reserve"]>>;
  try {
    hold = await store.reserve(scope, fingerprint);
  } catch (error) {
    return storeFailure(core, operation, context, error, KEY_NOT_READ);
  }
  if (hold.kind === "reserved")
    return executeHeld(core, catalog, operation, validated, context, scope);
  if (!samePayload(declaration, hold.fingerprint, fingerprint))
    return failureEnvelope(
      core,
      id,
      schemaVersionOf(operation),
      failureOf("IDEMPOTENCY_KEY_CONFLICT", {
        message: "the key was used with other arguments",
        field: "/idempotencyKey",
        hint: { text: "use a new key" },
      }),
    );
  let held: HeldOutcome;
  let claimed: boolean;
  try {
    held = await hold.outcome;
    claimed = held.state === "unknown" && (await store.claim(scope));
  } catch (error) {
    return storeFailure(core, operation, context, error, KEY_NOT_READ);
  }
  if (held.state === "settled") return held.answer;
  // the key's request refused, so nothing happened: this request reserves the key anew and runs. An unknown key is
  // taken by the one repeat that claims it, and the others wait on that one as on any key in flight: it reconciles, or,
  // for a `replay-safe` operation without a reconciliation (`defineOperation` allows no other keyed operation without
  // one), runs the work again (ATIP-0043 1 step 5), and the key stays unknown if that run does nothing (step 8)
  if (!claimed) return executeOnce(core, catalog, operation, validated, context);
  if (operation.definition?.spec.reconciliation === undefined)
    return executeHeld(core, catalog, operation, validated, context, scope, "unknown");
  return reconcile(core, catalog, operation, validated, context, scope);
};

/**
 * A repeat that claimed a key whose first outcome is unknown (ATIP-0043 1 step 5): the operation's reconciler asks the
 * system that holds the effect. Work found done settles the key with its answer; work that never started runs now,
 * under the claim; otherwise the key goes back to unknown and the repeat is refused with the operation's `REQUIRED`
 * code, naming the inspection step.
 */
const reconcile = async (
  core: Core,
  catalog: Catalog,
  operation: CatalogOperation,
  validated: Validated,
  context: OperationContext<unknown>,
  scope: string,
): Promise<Envelope> => {
  const definition = operation.definition as AnyOperation;
  const reconciliation = definition.spec.reconciliation as Reconciliation<
    unknown,
    unknown,
    unknown
  >;
  const values = validated.values as Record<string, unknown>;
  const reconciler = reconciliation.reconcile;
  const found =
    reconciler === undefined
      ? undefined
      : await run(core, context, () => reconciler(values, context));
  if (found?.kind === "data" && found.value.outcome === "done") {
    const data =
      definition.spec.effect === "destructive"
        ? committedReport({}, found.value.data)
        : found.value.data;
    const envelope = answerOf(core, catalog, operation, validated, { kind: "data", value: data });
    return finishKey(core, operation, context, scope, "settle", envelope);
  }
  if (found?.kind === "data" && found.value.outcome === "not-started")
    return executeHeld(core, catalog, operation, validated, context, scope);
  if (found?.kind === "failure" && !found.defect) {
    // a failure that ran is how the work ended; a refusal (the system that holds the effect is unavailable) answers
    // this repeat only
    const envelope = answerOf(core, catalog, operation, validated, found);
    const finish = refusal(envelope) ? "unknown" : "settle";
    return finishKey(core, operation, context, scope, finish, envelope);
  }
  await markUnknown(core, context, scope);
  const id = definition.spec.operation as string;
  const step = reconciliation.inspect(values);
  const text = step.reason ?? "see whether the work of the first request with this key happened";
  const required = failureOf(reconciliation.error.code, {
    message:
      "the outcome of the first request with this key is unknown, so the key stays reserved; nothing was started again",
    field: "/idempotencyKey",
    hint: { text, operation: step.operation, arguments: step.arguments },
  });
  return failureEnvelope(core, id, schemaVersionOf(operation), required, {
    next: [{ ...step, reason: text }],
  });
};
