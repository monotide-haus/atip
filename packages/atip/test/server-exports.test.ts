/**
 * What a server asks the package before the core does: whether arguments break a declared constraint (ATIP-0023 1.1),
 * and which route a request path resolves to (ATIP-0037 1.3).
 */
import { describe, expect, test } from "bun:test";
import { Effect } from "effect";
import { z } from "zod";
import {
  atLeastOne,
  atMostOne,
  constraintFailure,
  defineCollection,
  defineOperation,
  defineTool,
  forbids,
  report,
  routeResolver,
} from "../src/index.ts";
import { reserved } from "../src/zod.ts";

const notes = defineTool({
  name: "notes",
  version: "1.0.0",
  level: "L1",
  surface: "v1",
  collections: [defineCollection({ collection: "notes", summary: "Notes: get, export" })],
  operations: [
    defineOperation(
      {
        operation: "search",
        summary: "Search the notes",
        effect: "read",
        input: z.object({
          author: z.string().optional().describe("The author"),
          topic: z.string().optional().describe("The topic"),
          place: z.string().default("here").describe("The place"),
          everywhere: z.boolean().optional().describe("Every place"),
          kind: z.enum(["note", "draft"]).optional().describe("The kind"),
        }),
        constraints: [
          atLeastOne("author", "topic"),
          atMostOne("place", "everywhere"),
          forbids("kind", ["place"], ["draft"]),
        ],
        outputs: [report("Found", { type: "object" })],
        examples: [{ author: "a" }],
      },
      () => Effect.succeed({}),
    ),
    defineOperation(
      {
        operation: "notes.get",
        summary: "Get a note",
        effect: "read",
        input: z.object({ id: reserved.id }),
        outputs: [report("Note", { type: "object" })],
        examples: [{ id: "a" }],
      },
      () => Effect.succeed({}),
    ),
    defineOperation(
      {
        operation: "notes.export",
        summary: "Export the notes",
        effect: "read",
        on: "collection",
        input: z.object({}),
        outputs: [report("Exported", { type: "object" })],
        examples: [{}],
      },
      () => Effect.succeed({}),
    ),
  ],
});

const search = notes.catalog("http").operations.get("search");

/** The argument a refusal of `constraintFailure` points at, or `undefined` when it refuses nothing. */
const broken = (args: Record<string, string | boolean>, naming?: string) => {
  if (search === undefined) throw new Error("search is not served");
  return constraintFailure(search, args, naming)?.details.field;
};

describe("constraintFailure", () => {
  test("answers the first constraint the arguments break, and nothing when they break none", () => {
    expect(broken({})).toBe("/author");
    expect(broken({ author: "a", place: "there", everywhere: true })).toBe("/everywhere");
    expect(broken({ author: "a" })).toBeUndefined();
  });

  test("with `naming`, judges only the constraints that name that argument", () => {
    // the call has no author and no topic yet, which says nothing about adding a place
    expect(broken({ everywhere: true, place: "there" }, "place")).toBe("/everywhere");
    expect(broken({ place: "there" }, "place")).toBeUndefined();
    expect(broken({ kind: "draft", place: "there" }, "place")).toBe("/place");
    expect(broken({ kind: "note", place: "there" }, "place")).toBeUndefined();
  });

  test("an argument at its default, or a false boolean, is not given", () => {
    expect(broken({ everywhere: true, place: "here" }, "place")).toBeUndefined();
    expect(broken({ everywhere: false, place: "there" }, "place")).toBeUndefined();
  });
});

describe("routeResolver", () => {
  const resolve = routeResolver(notes.catalog("http"), "/api");
  const operations = (path: string) => {
    const found = resolve(path);
    return found.kind === "route"
      ? [found.route.operations.map(({ document }) => document.operation), found.params]
      : found.kind;
  };

  test("decodes each segment once, a literal one before an id", () => {
    expect(operations("/api/v1/notes/a%3Ab")).toEqual([["notes.get"], { id: "a:b" }]);
    expect(operations("/api/v1/%6Eotes/%65xport")).toEqual([["notes.export"], {}]);
  });

  test("finds no route for an empty segment or another base", () => {
    expect(operations("/api/v1/notes/")).toBe("not-found");
    expect(operations("/v1/notes/a")).toBe("not-found");
  });
});
