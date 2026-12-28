/**
 * `authenticate` fails when a presented credential cannot be judged because something the judgement needs
 * is down (ATIP-0038 1.4): the request is answered with that code's status, never as a request without a caller.
 */
import { describe, expect, test } from "bun:test";
import { Effect } from "effect";
import { z } from "zod";
import {
  type Authentication,
  defineError,
  defineOperation,
  defineTool,
  fetchHandler,
  toWebHandler,
  type Observation,
  report,
  type ToolFailure,
} from "../src/index.ts";
import { plain, told } from "./support.ts";

const IssuerDown = defineError({
  code: "ISSUER_UNAVAILABLE",
  meaning: "The issuer of credentials cannot be reached",
  fix: "Repeat later",
});
const IssuerDenied = defineError({
  code: "ISSUER_DENIED",
  meaning: "The issuer refuses this",
  fix: "None",
});
const Unlisted = defineError({
  code: "DIRECTORY_UNAVAILABLE",
  meaning: "Listed by no operation",
  fix: "None",
});

const build = () => {
  const calls: Array<string> = [];
  const tool = defineTool({
    name: "gate",
    version: "1.0.0",
    level: "L1",
    surface: "v1",
    operations: [
      defineOperation(
        {
          operation: "ping",
          summary: "Answer pong",
          effect: "read",
          input: z.object({}),
          outputs: [report("Pong", z.object({ pong: z.boolean() }))],
          errors: [IssuerDown, IssuerDenied],
          examples: [{}],
        },
        () => Effect.sync(() => (calls.push("ping"), { pong: true })),
      ),
    ],
  });
  return { tool, calls };
};

const handlerOf = (
  authenticate: (request: Request) => Effect.Effect<Authentication, ToolFailure>,
  observe?: (event: Observation) => void,
) => {
  const built = build();
  const handler = toWebHandler(
    fetchHandler(built.tool, {
      base: "/api",
      open: ["ping"],
      authenticate,
      requestMeta: plain(() => ({ "x-request-id": "r-1" })),
      ...(observe === undefined ? {} : { observe: told(observe) }),
    }),
  );
  return { ...built, handler };
};

const get = (
  handler: (request: Request) => Promise<Response>,
  path: string,
  headers: Record<string, string> = { authorization: "Bearer t" },
) => handler(new Request(`https://gate.example${path}`, { headers }));

describe("a credential that cannot be judged", () => {
  test("is the 503 of its code with Retry-After, without meta.operation, a challenge or a caller; the handler never runs", async () => {
    const events: Array<Observation> = [];
    const { handler, calls } = handlerOf(
      () => IssuerDown.fail({ message: "the issuer keys cannot be fetched", retryAfter: 7 }),
      (event) => events.push(event),
    );
    const answer = await get(handler, "/api/v1/ping");
    expect(answer.status).toBe(503);
    expect(answer.headers.get("content-type")).toBe("application/problem+json");
    expect(answer.headers.get("retry-after")).toBe("7");
    expect(answer.headers.get("cache-control")).toBe("no-store");
    expect(answer.headers.get("www-authenticate")).toBeNull();
    const body = (await answer.json()) as {
      error: Record<string, unknown>;
      meta: Record<string, unknown>;
    };
    expect(body.error).toMatchObject({
      code: "ISSUER_UNAVAILABLE",
      retryable: true,
      refused: true,
      retryAfter: 7,
    });
    expect(body.meta).not.toHaveProperty("operation");
    expect(body.meta).toMatchObject({ "x-request-id": "r-1" });
    expect(calls).toEqual([]);
    expect(events).toMatchObject([{ status: 503, code: "ISSUER_UNAVAILABLE" }]);
    expect(events[0]?.operation).toBeUndefined();
    expect(events[0]?.error).toBeUndefined();
  });

  test("has no Retry-After when the failure gives no retryAfter", async () => {
    const { handler } = handlerOf(() => IssuerDown.fail({ message: "down" }));
    const answer = await get(handler, "/api/v1/ping");
    expect(answer.status).toBe(503);
    expect(answer.headers.get("retry-after")).toBeNull();
  });

  test("does not degrade to no caller: an open route and a discovery route answer 503 too, and a request without a credential still reaches the open route", async () => {
    const { handler, calls } = handlerOf((request) =>
      request.headers.get("authorization") === null
        ? Effect.succeed({ missing: { message: "no credential", reason: "MISSING" } })
        : IssuerDown.fail({ message: "down" }),
    );
    expect((await get(handler, "/api/v1/ping")).status).toBe(503);
    expect((await get(handler, "/api/v1/openapi.json")).status).toBe(503);
    expect((await get(handler, "/api/v1/nowhere")).status).toBe(503);
    expect(calls).toEqual([]);
    const anonymous = await get(handler, "/api/v1/ping", {});
    expect(anonymous.status).toBe(200);
    expect(calls).toEqual(["ping"]);
  });
});

describe("a failure authenticate may not fail with", () => {
  const defects: Array<[string, () => unknown]> = [
    ["a code in no registry", () => Unlisted.make({ message: "down" })],
    ["a code that is no UNAVAILABLE", () => IssuerDenied.make({ message: "no" })],
    [
      "a value that is no ToolFailure",
      () => ({ code: "ISSUER_UNAVAILABLE", details: { message: "down" } }),
    ],
  ];
  for (const [name, failure] of defects) {
    test(`${name} is a defect: 500 INTERNAL with the fixed message, observed, the handler never runs`, async () => {
      const events: Array<Observation> = [];
      const { handler, calls } = handlerOf(
        () => Effect.fail(failure() as never),
        (event) => events.push(event),
      );
      const answer = await get(handler, "/api/v1/ping");
      expect(answer.status).toBe(500);
      expect(await answer.json()).toMatchObject({
        error: { code: "INTERNAL", message: "an unexpected defect" },
      });
      expect(calls).toEqual([]);
      expect(events).toMatchObject([{ status: 500, code: "INTERNAL" }]);
      expect(events[0]?.error).toBeInstanceOf(Error);
    });
  }
});
