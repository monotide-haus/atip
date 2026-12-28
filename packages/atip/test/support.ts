/** What the tests of the bindings share: hooks written as plain functions, and a file that is not there. */
import { Effect, PlatformError } from "effect";

/** `tell` as a hook that answers nothing, such as `observe`, `defect` and the two outputs of a `CliIo`. */
export const told =
  <Told extends ReadonlyArray<unknown>>(tell: (...what: Told) => unknown) =>
  (...what: Told): Effect.Effect<void> =>
    Effect.sync(() => void tell(...what));

/** `say` as a hook that answers with what it returns, such as `authenticate`; what it throws is a defect. */
export const plain =
  <Asked extends ReadonlyArray<unknown>, Said>(say: (...what: Asked) => Said) =>
  (...what: Asked): Effect.Effect<Said> =>
    Effect.sync(() => say(...what));

/** A `CliIo.readFile` that finds no file. */
export const noFile = (path: string) =>
  Effect.fail(
    PlatformError.systemError({
      _tag: "NotFound",
      module: "FileSystem",
      method: "readFile",
      pathOrDescriptor: path,
    }),
  );
