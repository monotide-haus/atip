/**
 * The catalog `defineTool` derives for acme equals the reference catalog of examples/core: every `schema` answer
 * (`schema-<kind>-acme[.<selector>].json`) is what acme's `schema` operation answers on the CLI for that selector, with
 * zod schemas (test/acme.ts) and with Effect Schema (test/acme-effect.ts). The Effect acme's output schemas say what
 * the recorded ones say as Effect Schema writes it; `EFFECT_OUTPUT_SCHEMAS` names each place where its words differ.
 */
import { Effect } from "effect";
import { expect, test } from "bun:test";
import { readdirSync, readFileSync } from "node:fs";
import { type Json, sortedJson } from "../src/json.ts";
import { acme } from "./acme.ts";
import { acmeEffect } from "./acme-effect.ts";

const CORE = new URL("../../../examples/core/", import.meta.url);
const SELECTOR: Readonly<
  Record<
    string,
    (selector: string, expected: { readonly data: Record<string, Json> }) => Record<string, unknown>
  >
> = {
  tree: (_selector, expected) =>
    expected.data["query"] === undefined ? {} : { search: expected.data["query"] },
  collection: (selector) => ({ collection: selector }),
  operation: (selector) => ({ operation: selector }),
  schemas: (selector) => ({ operation: selector, schemas: true }),
  errors: () => ({ errors: true }),
  error: (selector) => ({ error: selector }),
  warnings: () => ({ warnings: true }),
  warning: (selector) => ({ warning: selector }),
};

const SAFE = 9007199254740991;
/** `Schema.Int`: Effect states the safe-integer bounds (ATIP-0019 2) that the recorded schemas leave unsaid. */
const count = (description?: string) => ({
  type: "integer",
  minimum: 0,
  maximum: SAFE,
  ...(description === undefined ? {} : { description }),
});
/** `Schema.Literals`: Effect writes `type: "string"` beside the `enum` (and an `enum` of one for a `const`). */
const strings = (...values: ReadonlyArray<string>) => ({ type: "string", enum: values });

/** Where Effect writes the shared `Member` and `Profile` otherwise, in every operation that publishes them. */
const member = (operation: string): ReadonlyArray<readonly [string, string, Json | undefined]> => [
  // a structural enum: Effect has no enum of objects; a union of closed objects of literals admits the same values
  [
    operation,
    "/Member/properties/badge",
    {
      anyOf: [
        {
          type: "object",
          properties: { kind: strings("gold") },
          required: ["kind"],
          additionalProperties: false,
        },
        {
          type: "object",
          properties: { kind: strings("silver"), since: { type: "number", enum: [2024] } },
          required: ["kind", "since"],
          additionalProperties: false,
        },
      ],
      description:
        "A structural enum on a member kept whole: allowed, since it is not a cut node (ATIP-0030 5).",
    },
  ],
  // `not` has no Effect Schema: the note is any JSON value, and its description says it is never a whole Profile
  [
    operation,
    "/Member/properties/note",
    {
      description:
        "Free-form note; never a whole Profile. Not a cut node, so projection leaves its schema, and the shared Profile it names, unchanged.",
    },
  ],
  // a union of scalars: Effect writes anyOf where the recording writes a list of types
  [
    operation,
    "/Member/properties/attributes/additionalProperties",
    { anyOf: [{ type: "string" }, { type: "number" }, { type: "boolean" }] },
  ],
  // a record of any JSON: Effect writes the bare object the recording spells with an empty properties member
  [operation, "/Member/properties/settings/properties", undefined],
  [operation, "/Member/properties/settings/additionalProperties", undefined],
  [operation, "/Profile/properties/timezone", strings("UTC", "Asia/Seoul", "Europe/Berlin")],
];

/**
 * Where the output schemas the Effect acme publishes differ from the recorded ones: the operation, the pointer into its
 * `schemas` answer's `schemas`, and the value Effect publishes there (`undefined`: none). Each says the same of the
 * data acme answers; the reason is on the line or the helper.
 */
const EFFECT_OUTPUT_SCHEMAS: ReadonlyArray<readonly [string, string, Json | undefined]> = [
  ["build", "/BuildResult/properties/artifacts", count()],
  ["build", "/BuildEvent/properties/status", strings("started", "done")],
  [
    "deploys.create",
    "/DeployAccepted/properties/state",
    { ...strings("accepted"), description: "Accepted, not done" },
  ],
  [
    "deploys.get",
    "/DeployStatus/properties/state",
    strings("accepted", "running", "done", "failed", "cancelled"),
  ],
  [
    "deploys.history",
    "/DeployHistoryReport/properties/deployments/items/properties/state",
    strings("succeeded", "failed", "running"),
  ],
  ["filters.test", "/FilterTestReport/properties/matched", count()],
  ["lint", "/LintReport/properties/files/items/properties/problems", count()],
  ...member("members.create"),
  [
    "members.delete",
    "/DeleteReport/properties/effects/items/properties/action",
    strings("delete", "append"),
  ],
  ["members.export", "/ExportPage/properties/total", count()],
  ...member("members.get"),
  ...member("members.list"),
  [
    "members.purge",
    "/PurgeReport/properties/effects/items/properties/action",
    strings("delete", "append"),
  ],
  ["members.purge", "/PurgeReport/properties/deleted", count("Present after a commit")],
  [
    "members.select",
    "/MemberSelectReport/properties/members/items/properties/role",
    strings("owner", "maintainer", "member"),
  ],
  ...member("members.update"),
  ["quota.get", "/Quota/properties/limit", count()],
  ["quota.get", "/Quota/properties/used", count()],
];

/** `schemas` with `value` at `pointer` (removed for `undefined`). */
const patched = (schemas: Record<string, Json>, pointer: string, value: Json | undefined): void => {
  const tokens = pointer.slice(1).split("/");
  const last = tokens.pop() as string;
  const parent = tokens.reduce(
    (node: Record<string, Json>, token) => node[token] as Record<string, Json>,
    schemas,
  );
  if (value === undefined) delete parent[last];
  else parent[last] = value;
};

const files = readdirSync(CORE).filter((name) => /^schema-[a-z]+-acme(\..+)?\.json$/.test(name));

for (const [library, make] of [
  ["zod", acme],
  ["Effect Schema", acmeEffect],
] as const)
  test.each(files)(`${library}: %s`, async (name) => {
    const [, kind, selector] = /^schema-([a-z]+)-acme(?:\.(.+))?\.json$/.exec(
      name,
    ) as RegExpExecArray;
    const expected = JSON.parse(readFileSync(new URL(name, CORE), "utf8")) as {
      data: Record<string, Json> & { schemas?: Record<string, Json> };
    };
    const tool = make();
    const answer = await Effect.runPromise(
      tool.handle("cli", {
        operation: "schema",
        arguments: SELECTOR[kind as string]?.(selector ?? "", expected) ?? {},
      }),
    );
    expect(answer.kind).toBe("envelope");
    const envelope =
      answer.kind === "envelope" ? (answer.envelope as { data: Record<string, Json> }) : undefined;
    if (library === "Effect Schema" && kind === "schemas")
      for (const [operation, pointer, value] of EFFECT_OUTPUT_SCHEMAS)
        if (operation === selector) patched(expected.data.schemas ?? {}, pointer, value);
    if (expected.data["query"] !== undefined) {
      // which operations a search answers and their order are the tool's choice (ATIP-0026 1.1), as check.ts judges them:
      // every entry is the tree's own, unchanged, and the rest of the answer is the recorded one
      const tree = await Effect.runPromise(
        tool.handle("cli", { operation: "schema", arguments: {} }),
      );
      const entries = (
        (tree.kind === "envelope"
          ? (tree.envelope as { data: Record<string, Json> }).data["operations"]
          : []) as ReadonlyArray<Record<string, Json>>
      ).map((entry) => sortedJson(entry));
      const answered = (envelope?.data["operations"] ?? []) as ReadonlyArray<Json>;
      for (const entry of answered) expect(entries).toContain(sortedJson(entry));
      const rest = (document: unknown) => {
        const { data, ...others } = document as { data: Record<string, Json> };
        const { operations: _operations, ...members } = data;
        return sortedJson({ ...others, data: members });
      };
      expect(rest(envelope)).toBe(rest(expected));
      return;
    }
    expect(sortedJson(envelope)).toBe(sortedJson(expected));
  });
