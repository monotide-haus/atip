/**
 * Every request of the generated client of `acme` is the one `renderHttpStep` renders for the same step (brief F4,
 * ATIP-0037 4): the steps every example holds, the examples each operation document names, and one route of each
 * operation.
 */
import { afterAll, beforeAll, expect, test } from "bun:test";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { type HttpStep, renderHttpStep, type StepLike } from "../../src/index.ts";
import { isJsonObject, type Json, type JsonObject } from "../../src/json.ts";
import { acme } from "../acme.ts";
import { memberOf, recorder } from "./hand.ts";
import { type GeneratedClient, generateAcmeClient } from "./support.ts";

const catalog = acme().catalog("http");

let generated: GeneratedClient;
beforeAll(async () => {
  generated = await generateAcmeClient();
});
afterAll(() => generated.remove());

/** Every `{operation, arguments}` of an operation of the catalog inside a document. */
const stepsIn = (value: Json, found: Array<StepLike>): Array<StepLike> => {
  if (Array.isArray(value)) for (const item of value) stepsIn(item, found);
  else if (isJsonObject(value)) {
    const { operation, arguments: args } = value;
    if (typeof operation === "string" && isJsonObject(args) && catalog.operations.has(operation))
      found.push({ operation, arguments: args });
    for (const member of Object.values(value)) stepsIn(member, found);
  }
  return found;
};

const EXAMPLES = join(import.meta.dir, "../../../../examples");

const recorded = (readdirSync(EXAMPLES, { recursive: true }) as Array<string>)
  .filter((file) => file.endsWith(".json") && !file.includes("invalid"))
  .flatMap((file) => stepsIn(JSON.parse(readFileSync(join(EXAMPLES, file), "utf8")), []));

const declared: Array<StepLike> = [...catalog.operations].flatMap(([operation, { document }]) =>
  [
    ...((document["examples"] ?? []) as ReadonlyArray<JsonObject>),
    { id: "a:b@c", parent: "p.q~r" },
  ].map((args) => ({ operation, arguments: args })),
);

const written: ReadonlyArray<StepLike> = [
  {
    operation: "members.list",
    arguments: {
      team: "core",
      fields: ['labels["a,b"]', "profile.name"],
      cursor: "a=b/c?d#e+f %",
      all: false,
      limit: 2,
    },
  },
  {
    operation: "members.purge",
    arguments: { planDigest: "sha256:a b&c", team: "core", before: "2020-01-01", commit: true },
  },
  { operation: "members.delete", arguments: { id: "41", commit: true, planDigest: "sha256:0" } },
  {
    operation: "deploys.create",
    arguments: { environment: "staging", idempotencyKey: 'a"b\\c' },
  },
  { operation: "comments.create", arguments: { parent: "team:core@1.0", body: "Thanks 🙂" } },
  { operation: "members.get", arguments: { id: "purge" } },
  { operation: "members.get", arguments: { id: ".." } },
];

test("every step is sent as renderHttpStep renders it", async () => {
  expect(recorded.length).toBeGreaterThan(20);
  const { calls, fetch } = recorder();
  const client = generated.createClient({ baseUrl: "https://acme.example/api", fetch });
  for (const step of [...recorded, ...declared, ...written]) {
    const where = `${step.operation} ${JSON.stringify(step.arguments)}`;
    let expected: HttpStep | undefined;
    try {
      expected = renderHttpStep(catalog, step, "/api");
    } catch (cause) {
      // an argument a delete does not take is a type error to a caller of the client, which looks at none
      if (String(cause).includes("has no place in a DELETE request")) continue;
      expected = undefined;
    }
    // a recorded request may hold a key the server refuses, which the client does not send
    const key = step.arguments?.["idempotencyKey"];
    if (key !== undefined && !(typeof key === "string" && /^[!-~]{1,255}$/.test(key)))
      expected = undefined;

    calls.length = 0;
    const answer = await memberOf(client, step.operation)?.(step.arguments);
    if (expected === undefined) {
      expect(answer?.error.code, where).toBe("unsent");
      expect(calls, where).toEqual([]);
      continue;
    }
    const sent = calls[0];
    // a header's name has no case on the wire
    const headers = Object.fromEntries(
      Object.entries(sent?.headers ?? {}).map(([name, value]) => [name.toLowerCase(), value]),
    );
    expect({ method: sent?.method, url: sent?.url, headers, body: sent?.body }, where).toEqual({
      method: expected.method,
      url: `https://acme.example${expected.path}`,
      headers: expected.headers as Record<string, string>,
      body: expected.body === undefined ? undefined : JSON.stringify(expected.body),
    });
  }
});
