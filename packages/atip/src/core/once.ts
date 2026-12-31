/**
 * A run under an idempotency key (ATIP-0043 1): replay, conflict, the wait on a key in flight, reconciliation, and how a run leaves its key.
 */
import { Effect } from "effect";
import { type Catalog, type CatalogOperation, definitionOf, operationOf } from "../catalog.ts";
import {
  type AnswerEnvelope,
  built,
  type Core,
  failureEnvelope,
  failureOf,
  type IdempotencyStore,
  schemaVersionOf,
  type Validated,
} from "../core.ts";
import { fingerprintOf, samePayload } from "../idempotency.ts";
import { sortedJson } from "../json.ts";
import type { OperationContext } from "../operation.ts";
import { answerOf, changesNothing, refusal } from "./answer.ts";
import { committedReport, execute, type Finish, type Ran, storeFailure } from "./execute.ts";
import { type ActiveHost, asked, awaited, DEFECT_MESSAGE } from "./services.ts";
import { reportDefect, run } from "./user-code.ts";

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

/** A request that holds its key `in-flight`: what it runs, and the key it finishes. */
interface Held<R, RHost> {
  readonly core: Core<R>;
  readonly catalog: Catalog<R>;
  readonly host: ActiveHost<RHost>;
  readonly operation: CatalogOperation<R>;
  readonly validated: Validated;
  readonly context: OperationContext<unknown>;
  readonly keys: IdempotencyStore<R>;
  readonly scope: string;
}

/** Marks the key unknown. A store that cannot changes no answer: one that says so is true either way. */
const markUnknown = <R, RHost>({
  host,
  keys,
  scope,
}: Held<R, RHost>): Effect.Effect<void, never, R | RHost> =>
  Effect.catchTag(
    asked(KEY_NOT_WRITTEN, () => keys.markUnknown(scope)),
    "StoreBroke",
    ({ cause }) => reportDefect(host, cause),
  );

/**
 * Finishes the key and gives the answer of the request. When the store cannot settle it, the answer is `INTERNAL`: a
 * store may keep the row in the transaction of the work, so nobody knows whether that was applied. A refusal stays true
 * and is given. The key is then marked unknown, so that no request waits on it forever.
 */
const finishKey = <R, RHost>(
  held: Held<R, RHost>,
  finish: Finish,
  envelope: AnswerEnvelope,
): Effect.Effect<AnswerEnvelope, never, R | RHost> => {
  const { core, host, keys, operation, scope } = held;
  if (finish === "unknown") return Effect.as(markUnknown(held), envelope);
  return asked(KEY_NOT_WRITTEN, () =>
    finish === "settle" ? keys.settle(scope, envelope) : keys.release(scope),
  ).pipe(
    Effect.as(envelope),
    Effect.catchTag("StoreBroke", (error) =>
      storeFailure(core, host, operation, error).pipe(
        Effect.tap(markUnknown(held)),
        Effect.map((failure) => (finish === "settle" ? failure : envelope)),
      ),
    ),
  );
};

/**
 * Runs a request whose key it holds `in-flight`, then finishes the key, whatever happens, so that no request waiting
 * on it waits forever. A refusal frees the key: nothing happened. An unknown outcome keeps the key reserved and bound
 * to its payload (ATIP-0043 1 steps 4 and 5): a repeat with another payload is refused, and one with the same payload
 * reconciles, or runs again once when the operation is `replay-safe` without a reconciliation. `nothingDone` is how a run
 * that did nothing leaves the key: `release`, or `unknown` for that second run, which says nothing of the first one
 * (step 8). A caller that leaves interrupts only what comes before the work, so then nothing was done either.
 */
const executeHeld = <R, RHost>(
  held: Held<R, RHost>,
  nothingDone: "release" | "unknown" = "release",
): Effect.Effect<AnswerEnvelope, never, R | RHost> => {
  const { catalog, context, core, host, keys, operation, scope, validated } = held;
  return execute(core, catalog, host, operation, validated, context).pipe(
    // the operation's own code has answered for its defects already: this is one of what stands around it
    // failure-policy: a defect around the operation's code goes to the `defect` hook and is answered as `INTERNAL`
    Effect.catchDefect((defect) =>
      Effect.as(reportDefect(host, defect), {
        envelope: failureEnvelope(
          core,
          operation.document.operation,
          schemaVersionOf(operation),
          failureOf("INTERNAL", { message: DEFECT_MESSAGE }),
        ),
        finish: "unknown",
      } satisfies Ran),
    ),
    Effect.onInterrupt(() =>
      nothingDone === "unknown"
        ? markUnknown(held)
        : Effect.catchTag(
            asked(KEY_NOT_WRITTEN, () => keys.release(scope)),
            "StoreBroke",
            ({ cause }) => Effect.andThen(reportDefect(host, cause), markUnknown(held)),
          ),
    ),
    Effect.flatMap(({ envelope, finish }) =>
      finishKey(held, finish === "release" ? nothingDone : finish, envelope),
    ),
  );
};

/**
 * An answer with idempotency (ATIP-0043 1): a repeat returns the first answer, another payload under the key is refused,
 * and a repeat of a key whose first outcome is unknown reconciles or is refused. A request that changes nothing uses no
 * key (step 7).
 */
export const executeOnce = Effect.fnUntraced(function* <R, RHost>(
  core: Core<R>,
  catalog: Catalog<R>,
  host: ActiveHost<RHost>,
  operation: CatalogOperation<R>,
  validated: Validated,
  context: OperationContext<unknown>,
): Effect.fn.Return<AnswerEnvelope, never, R | RHost> {
  const key = keyOf(core, operation, validated);
  const keys = core.idempotency;
  if (key === undefined || keys === undefined)
    return (yield* execute(core, catalog, host, operation, validated, context)).envelope;
  const id = operation.document.operation;
  // the context joins the scope in its canonical form: one key in two contexts is two keys (ATIP-0043 1 step 1)
  const scope = JSON.stringify([
    catalog.tool,
    id,
    context.caller ?? null,
    context.context === undefined ? null : sortedJson(context.context),
    key,
  ]);
  const held: Held<R, RHost> = { core, catalog, host, operation, validated, context, keys, scope };
  const declaration = operationOf(core.catalog, id);
  const fingerprint = fingerprintOf(declaration, validated);
  const { interruptible } = host;
  const attempt = Effect.gen(function* () {
    const hold = yield* asked(KEY_NOT_READ, () => keys.reserve(scope, fingerprint));
    if (hold.kind === "reserved") return yield* executeHeld(held);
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
    const outcome = yield* awaited(KEY_NOT_READ, interruptible, hold.outcome);
    if (outcome.state === "settled") return built(outcome.answer);
    // the key's request refused, so nothing happened: this request reserves the key anew and runs. An unknown key is
    // taken by the one repeat that claims it, and the others wait on that one as on any key in flight: it reconciles, or,
    // for a `replay-safe` operation without a reconciliation (`defineOperation` allows no other keyed operation without
    // one), runs the work again (ATIP-0043 1 step 5), and the key stays unknown if that run does nothing (step 8)
    if (outcome.state === "released" || !(yield* asked(KEY_NOT_READ, () => keys.claim(scope))))
      return undefined;
    return yield* operation.definition?.spec.reconciliation === undefined
      ? executeHeld(held, "unknown")
      : // a caller that leaves while the reconciler asks, or a defect around it, leaves the key as it was found
        Effect.onError(reconcile(held), () => markUnknown(held));
  }).pipe(Effect.catchTag("StoreBroke", (error) => storeFailure(core, host, operation, error)));
  let answer: AnswerEnvelope | undefined;
  while (answer === undefined) answer = yield* attempt;
  return answer;
});

/**
 * A repeat that claimed a key whose first outcome is unknown (ATIP-0043 1 step 5): the operation's reconciler asks the
 * system that holds the effect. Work found done settles the key with its answer; work that never started runs now,
 * under the claim; otherwise the key goes back to unknown and the repeat is refused with the operation's `REQUIRED`
 * code, naming the inspection step.
 */
const reconcile = Effect.fnUntraced(function* <R, RHost>(
  held: Held<R, RHost>,
): Effect.fn.Return<AnswerEnvelope, never, R | RHost> {
  const { catalog, context, core, host, operation, validated } = held;
  const definition = definitionOf(operation);
  const { reconciliation } = definition.spec;
  if (reconciliation === undefined)
    return yield* Effect.die(new Error(`${operation.document.operation} has no reconciliation`));
  const { values } = validated;
  const reconciler = reconciliation.reconcile;
  const found =
    reconciler === undefined
      ? undefined
      : yield* run(core, host, context, () => reconciler({ call: context, input: values }));
  if (found?.kind === "data" && found.value.outcome === "done") {
    const data =
      definition.spec.effect === "destructive"
        ? committedReport({}, found.value.data)
        : found.value.data;
    const envelope = answerOf(core, catalog, operation, validated, { kind: "data", value: data });
    return yield* finishKey(held, "settle", envelope);
  }
  if (found?.kind === "data" && found.value.outcome === "not-started")
    return yield* executeHeld(held);
  if (found?.kind === "failure" && !found.defect) {
    // a failure that ran is how the work ended; a refusal (the system that holds the effect is unavailable) answers
    // this repeat only
    const envelope = answerOf(core, catalog, operation, validated, found);
    const finish = refusal(envelope) ? "unknown" : "settle";
    return yield* finishKey(held, finish, envelope);
  }
  yield* markUnknown(held);
  const id: string = definition.spec.operation;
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
});
