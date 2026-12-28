/**
 * What the core asks while it runs a request: the stores and the `authorize` hook a tool was defined with, each a
 * service over the Promises of its public interface, and what the binding told of the request.
 */
import { Context, Data, Effect, Layer } from "effect";
import { SecureRandom } from "effect/crypto";
import type {
  Authorization,
  AuthorizeRequest,
  Core,
  Envelope,
  HeldOutcome,
  HostContext,
  IdempotencyStore,
} from "../core.ts";
import type { PlanStore } from "../plan-memory.ts";

/**
 * What the binding told of the request that runs. The code of the operation runs under it too, but the key is no
 * export, so it never sees it.
 */
export const CurrentHost = Context.Reference<HostContext>(
  "@monotide/atip/core/services/CurrentHost",
  { defaultValue: () => ({}) },
);

/** What a method of a store threw: it may quote a query, so it goes to the `defect` hook alone. */
export class StoreFailure extends Data.TaggedError("StoreFailure")<{ readonly cause: unknown }> {}

const asked = <A>(method: () => A | Promise<A>): Effect.Effect<A, StoreFailure> =>
  Effect.tryPromise({
    try: () => Promise.resolve(method()),
    catch: (cause) => new StoreFailure({ cause }),
  });

/** What `reserve` found: the key is the caller's, or held with a payload and the outcome its request will have. */
type Hold =
  | { readonly kind: "reserved" }
  | {
      readonly kind: "held";
      readonly fingerprint: string;
      readonly outcome: Effect.Effect<HeldOutcome, StoreFailure>;
    };

/** The `IdempotencyStore` of a tool; absent without one. */
export class IdempotencyKeys extends Context.Service<
  IdempotencyKeys,
  {
    readonly reserve: (scope: string, fingerprint: string) => Effect.Effect<Hold, StoreFailure>;
    readonly claim: (scope: string) => Effect.Effect<boolean, StoreFailure>;
    readonly settle: (scope: string, answer: Envelope) => Effect.Effect<void, StoreFailure>;
    readonly release: (scope: string) => Effect.Effect<void, StoreFailure>;
    readonly markUnknown: (scope: string) => Effect.Effect<void, StoreFailure>;
  }
>()("@monotide/atip/core/services/IdempotencyKeys") {
  static readonly layer = (store: IdempotencyStore): Layer.Layer<IdempotencyKeys> =>
    Layer.succeed(IdempotencyKeys)({
      reserve: (scope, fingerprint) =>
        Effect.map(
          asked(() => store.reserve(scope, fingerprint)),
          (hold): Hold =>
            hold.kind === "reserved" ? hold : { ...hold, outcome: asked(() => hold.outcome) },
        ),
      claim: (scope) => asked(() => store.claim(scope)),
      settle: (scope, answer) => asked(() => store.settle(scope, answer)),
      release: (scope) => asked(() => store.release(scope)),
      markUnknown: (scope) => asked(() => store.markUnknown(scope)),
    });
}

/** The `PlanStore` of a tool with an operation that remembers plans; absent without one. */
export class PlanNotes extends Context.Service<
  PlanNotes,
  {
    readonly read: (key: string) => Effect.Effect<string | undefined, StoreFailure>;
    readonly write: (key: string, digest: string) => Effect.Effect<void, StoreFailure>;
    readonly take: (key: string) => Effect.Effect<string | undefined, StoreFailure>;
  }
>()("@monotide/atip/core/services/PlanNotes") {
  static readonly over = (store: PlanStore): PlanNotes["Service"] => ({
    read: (key) => asked(() => store.read(key)),
    write: (key, digest) => asked(() => store.write(key, digest)),
    take: (key) => asked(() => store.take(key)),
  });
}

/** What `authorize` threw, or rejected with. */
export class AuthorizeThrew extends Data.TaggedError("AuthorizeThrew")<{
  readonly cause: unknown;
}> {}

/** `authorize` gave no answer in the time it has. */
export class AuthorizeTimeout extends Data.TaggedError("AuthorizeTimeout")<{
  readonly timeout: number;
}> {
  override get message(): string {
    return `authorize gave no answer within ${this.timeout} ms`;
  }
}

/** The `authorize` hook of a tool; absent without one. */
export class Authorizer extends Context.Service<
  Authorizer,
  {
    /** Whether it is asked about the discovery builtins too. */
    readonly discovery: boolean;
    /** Its answer, or its throw, or the timeout, whichever comes first; a later answer or throw is dropped. */
    readonly check: (
      request: AuthorizeRequest,
    ) => Effect.Effect<unknown, AuthorizeThrew | AuthorizeTimeout>;
  }
>()("@monotide/atip/core/services/Authorizer") {
  static readonly layer = ({
    check,
    discovery,
    timeout,
  }: Authorization): Layer.Layer<Authorizer> => {
    const answer = (request: AuthorizeRequest) =>
      Effect.tryPromise({
        try: () => Promise.resolve<unknown>(check(request)),
        catch: (cause) => new AuthorizeThrew({ cause }),
      });
    return Layer.succeed(Authorizer)({
      discovery,
      check:
        timeout === undefined
          ? answer
          : (request) =>
              Effect.timeoutOrElse(answer(request), {
                duration: timeout,
                orElse: () => Effect.fail(new AuthorizeTimeout({ timeout })),
              }),
    });
  };
}

/** What a tool's core is run with: the services of what the tool was given, and the source of its keys. */
export const coreLayer = ({ idempotency, plans, authorization }: Core) =>
  Layer.mergeAll(
    SecureRandom.layerWebCrypto,
    idempotency === undefined ? Layer.empty : IdempotencyKeys.layer(idempotency),
    plans === undefined ? Layer.empty : Layer.succeed(PlanNotes)(PlanNotes.over(plans)),
    authorization === undefined ? Layer.empty : Authorizer.layer(authorization),
  );
