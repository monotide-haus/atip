/**
 * A request body read under two bounds: its deadline (ATIP-0038 2.1) and `input.maxBytes` (4.4).
 */
import { Bytes, Clock, Data, Duration, Effect } from "effect";
import { orDefect } from "../thrown.ts";

/** The body was not complete when its time was over. */
export class BodyExpired extends Data.TaggedError("BodyExpired") {}

/** The body holds more bytes than it may. */
export class BodyTooLarge extends Data.TaggedError("BodyTooLarge") {}

/** The body of one request, read once, in the time it has. */
export interface Body {
  /** Its first chunk that holds a byte, or `undefined` for a body that holds none. */
  readonly first: Effect.Effect<Uint8Array | undefined, BodyExpired>;
  /** The whole of it after `first`, `max` bytes at most: nothing is read once it holds more. */
  readonly rest: (
    first: Uint8Array | undefined,
    max: number,
  ) => Effect.Effect<Uint8Array, BodyExpired | BodyTooLarge>;
}

/** The body `stream`, which has `time` from `started`, in nanoseconds of the clock, to its last byte. */
export const bodyOf = (
  stream: NonNullable<Request["body"]>,
  started: bigint,
  time: Duration.Duration,
): Body => {
  const reader = stream.getReader();
  // a source that errors is a defect of the request: it is answered `INTERNAL`, and `observe` is told what it threw
  const read = orDefect(() => reader.read());
  // nobody waits for the cancel: a source that never ends it must not hold the answer
  const cancel = Effect.forkDetach(
    // failure-policy: a source that will not cancel changes no answer: the request is refused either way
    Effect.catch(
      Effect.tryPromise(() => reader.cancel()),
      () => Effect.void,
    ),
    { startImmediately: true },
  );
  const inTime = <A, E>(reading: Effect.Effect<A, E>): Effect.Effect<A, E | BodyExpired> =>
    Effect.flatMap(Clock.currentTimeNanos, (now) => {
      const left = Duration.subtract(time, Duration.nanos(now - started));
      return Duration.isGreaterThan(left, Duration.zero)
        ? Effect.timeoutOrElse(
            // the time is over, or the caller left
            Effect.onInterrupt(reading, () => cancel),
            { duration: left, orElse: () => Effect.fail(new BodyExpired()) },
          )
        : Effect.andThen(cancel, Effect.fail(new BodyExpired()));
    });
  return {
    first: inTime(
      Effect.gen(function* () {
        for (;;) {
          const { done, value } = yield* read;
          if (done) return undefined;
          if (value.length > 0) return value;
        }
      }),
    ),
    rest: (first, max) =>
      inTime(
        Effect.gen(function* () {
          const chunks: Array<Uint8Array> = [];
          let length = 0;
          for (let chunk = first; ;) {
            if (chunk !== undefined) {
              length += chunk.length;
              if (length > max) {
                yield* cancel;
                return yield* new BodyTooLarge();
              }
              chunks.push(chunk);
            }
            const { done, value } = yield* read;
            if (done) return Bytes.concat(chunks);
            chunk = value;
          }
        }),
      ),
  };
};
