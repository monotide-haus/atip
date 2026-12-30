/**
 * `ToolFailure` exposes `details.message` on `.message` (the standard `Error` property) so `catchTag("ToolFailure",
 * ({ message }) => ...)`, `Error.prototype.toString`, and Effect `Cause.pretty` read the refusal reason rather than an
 * empty string, without changing `UndeclaredFailure.message` or serialized JSON shape.
 */
import { describe, expect, test } from "bun:test";
import { Cause, Effect } from "effect";
import { CoreErrors, defineError, ToolFailure, UndeclaredFailure } from "../src/index.ts";

const Blocked = defineError({
  code: "THING_CONFLICT",
  meaning: "Another thing blocks this one",
  fix: "Remove the blocking thing",
});

describe("ToolFailure.message", () => {
  test("returns details.message from new ToolFailure, defineError.make, and CoreErrors.make", () => {
    const direct = new ToolFailure({
      code: "THING_CONFLICT",
      details: { message: "take_1 blocks it" },
    });
    const defined = Blocked.make({ message: "take_2 blocks it" });
    const core = CoreErrors.INPUT_INVALID.make({ message: "bad input" });

    expect(direct).toBeInstanceOf(Error);
    expect(direct.message).toBe("take_1 blocks it");
    expect(defined.message).toBe("take_2 blocks it");
    expect(core.message).toBe("bad input");
    expect(String(direct)).toBe("ToolFailure: take_1 blocks it");
    expect(Cause.pretty(Cause.fail(direct))).toContain("take_1 blocks it");
  });

  test("destructuring message in Effect.catchTag reads details.message", async () => {
    const read = await Effect.runPromise(
      Blocked.fail({ message: "blocked by policy" }).pipe(
        Effect.catchTag("ToolFailure", ({ code, message }) =>
          Effect.succeed(`${code}: ${message}`),
        ),
      ),
    );
    expect(read).toBe("THING_CONFLICT: blocked by policy");
  });

  test("preserves toJSON shape and keeps UndeclaredFailure.message free of details.message", () => {
    const secret = "secret-reason-9b1c";
    const failure = new ToolFailure({
      code: "ELSEWHERE_DENIED",
      details: { message: secret },
    });
    expect(JSON.parse(JSON.stringify(failure))).toEqual({
      _tag: "ToolFailure",
      code: "ELSEWHERE_DENIED",
      details: { message: secret },
    });
    const undeclared = new UndeclaredFailure("run", failure);
    expect(undeclared.message).toBe(
      "run failed with ELSEWHERE_DENIED, which the operation does not declare",
    );
    expect(undeclared.message).not.toContain(secret);
    expect(undeclared.cause).toBe(failure);
  });
});
