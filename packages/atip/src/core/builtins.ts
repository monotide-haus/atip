/**
 * The builtin operations `schema`, `skills.list` and `skills.get` (ATIP-0022 1, ATIP-0046 1).
 */
import { Result } from "effect";
import { Base64Url } from "effect/encoding";
import { type Catalog, type CatalogOperation, expectedAt } from "../catalog.ts";
import { search } from "../catalog/search.ts";
import { ToolFailure } from "../codes.ts";
import {
  type AnswerEnvelope,
  baseMeta,
  type Core,
  type CoreReply,
  type FailureEnvelope,
  failureEnvelope,
  failureOf,
  single,
  type Validated,
} from "../core.ts";
import { answerOf, operationFailure } from "./answer.ts";
import { isJsonObject, type Json, type JsonObject } from "../json.ts";
import { Answer, splitId } from "../operation.ts";
import { suggest } from "../suggest.ts";

const schemaFailure = (core: Core, failure: ToolFailure): CoreReply =>
  single(failureEnvelope(core, "schema", core.catalog.contractVersion, failure));

const refusedSelector = (field: string): ToolFailure =>
  failureOf("INPUT_INVALID", {
    message: "the schema operation refuses this selector",
    reason: "INVALID_VALUE",
    field,
  });

/** The `schema` operation (ATIP-0022 1) over a binding's catalog. */
export const schemaAnswer = (core: Core, catalog: Catalog, args: JsonObject): CoreReply => {
  const answer = (data: JsonObject, meta?: JsonObject): CoreReply => ({
    kind: "envelope",
    envelope: {
      ok: true,
      data,
      meta: { ...baseMeta(catalog, "schema", catalog.contractVersion), ...meta },
    },
  });
  if (args["errors"] === true) return answer({ kind: "errors", errors: catalog.errors });
  if (args["warnings"] === true) return answer({ kind: "warnings", warnings: catalog.warnings });
  if (typeof args["error"] === "string") {
    const entry = catalog.errors.find((row) => row.code === args["error"]);
    return entry === undefined
      ? schemaFailure(core, refusedSelector("/error"))
      : answer({ kind: "error", error: entry });
  }
  if (typeof args["warning"] === "string") {
    const entry = catalog.warnings.find((row) => row.code === args["warning"]);
    return entry === undefined
      ? schemaFailure(core, refusedSelector("/warning"))
      : answer({ kind: "warning", warning: entry });
  }
  const selected =
    typeof args["collection"] === "string"
      ? ({ selector: "collection", id: args["collection"] } as const)
      : typeof args["operation"] === "string"
        ? ({ selector: "operation", id: args["operation"] } as const)
        : undefined;
  if (selected !== undefined) {
    const { selector, id } = selected;
    const operation = selector === "operation" ? catalog.operations.get(id) : undefined;
    const collection = catalog.collections.get(id);
    if (args["schemas"] === true) {
      if (operation !== undefined) return answer(operation.schemas);
      if (collection !== undefined) return schemaFailure(core, refusedSelector("/schemas"));
    } else if (operation !== undefined) return answer(operation.document);
    else if (collection !== undefined) return answer(collection);
    const prefix = splitId(id).collection;
    const known =
      selector === "operation" && prefix !== undefined && catalog.collections.has(prefix);
    const expected =
      selector === "collection"
        ? [...catalog.collections.keys()]
        : expectedAt(catalog, known ? id : undefined);
    return schemaFailure(
      core,
      failureOf("OPERATION_NOT_FOUND", {
        message:
          selector === "collection"
            ? "no collection has this id"
            : known
              ? "no operation of the collection has this id"
              : "no operation or collection has this id",
        field: `/${selector}`,
        expected,
        suggestions: suggest(id, expected),
      }),
    );
  }
  if (typeof args["search"] === "string")
    return answer({
      ...catalog.tree,
      query: args["search"],
      operations: search(catalog, args["search"]),
    });
  const [first] = catalog.collections.keys();
  const short = catalog.binding === "mcp" || catalog.tree.groups !== undefined;
  if (!short || first === undefined) return answer(catalog.tree);
  // ATIP-0022 3.1: on MCP `tools/list` names every operation already, and a tool declares groups because it has many:
  // the entries of collections' operations are left out, and the step lists those of the first collection
  return answer(
    {
      ...catalog.tree,
      operations: catalog.tree.operations.filter(
        (entry) => splitId(entry.operation).collection === undefined,
      ),
    },
    {
      next: [
        {
          operation: "schema",
          arguments: { collection: first },
          reason: "a collection's operations are listed by its name",
        },
      ],
    },
  );
};

/** `error` without `planDigest` among the argument names it lists, its `details` too. */
const unlistedNames = <E extends JsonObject>(error: E): E => {
  const lists = ["expected", "suggestions", "details"].flatMap((member) => {
    const list = error[member];
    if (!Array.isArray(list)) return [];
    const kept =
      member === "details"
        ? list.map((detail: Json) => (isJsonObject(detail) ? unlistedNames(detail) : detail))
        : list.filter((name: Json) => name !== "planDigest");
    return [[member, kept] as const];
  });
  return lists.length === 0 ? error : { ...error, ...Object.fromEntries(lists) };
};

/** `refused` as a party that is shown no `planDigest` reads it (ATIP-0041 1.7). */
export const unlisted = (refused: FailureEnvelope): FailureEnvelope => ({
  ...refused,
  error: unlistedNames(refused.error),
});

/** The cursor of `skills.list` at `offset`: base64url of `skill:<offset>`, without padding. */
const skillCursor = (offset: number): string => Base64Url.encode(`skill:${offset}`);

/** The offset of a cursor `skills.list` printed; `undefined` for any other text. */
const offsetOf = (cursor: string): number | undefined => {
  const text = Result.getOrUndefined(Base64Url.decodeString(cursor));
  const offset = text === undefined ? null : /^skill:(0|[1-9][0-9]*)$/.exec(text);
  return offset === null ? undefined : Number(offset[1]);
};

/** The guide list `skills.list` (ATIP-0046 1.1), a page at a time. */
export const skillsListAnswer = (
  core: Core,
  catalog: Catalog,
  operation: CatalogOperation,
  validated: Validated,
): AnswerEnvelope => {
  const args = validated.echo;
  const guides = catalog.guides;
  let offset = 0;
  if (typeof args["cursor"] === "string") {
    const decoded = offsetOf(args["cursor"]);
    if (decoded === undefined || decoded > guides.length) {
      return operationFailure(
        core,
        operation,
        validated,
        failureOf("CURSOR_INVALID", {
          message: "skills.list printed no such cursor",
          reason: "FOREIGN",
          field: "/cursor",
          hint: { text: "start again from the first page: repeat the request without cursor" },
        }),
      );
    }
    offset = decoded;
  }
  const given = validated.values["limit"];
  const limit = args["all"] === true || typeof given !== "number" ? guides.length : given;
  const page = guides.slice(offset, offset + limit);
  const end = offset + page.length;
  const paged = args["limit"] !== undefined || args["cursor"] !== undefined;
  const result = new Answer(
    { items: page.map((guide) => ({ id: guide.id, description: guide.description })) },
    {
      page: {
        returned: page.length,
        ...(end < guides.length ? { nextCursor: skillCursor(end) } : {}),
        ...(paged ? { total: guides.length } : {}),
      },
    },
  );
  return answerOf(core, catalog, operation, validated, { kind: "data", value: result });
};

/** The guide `skills.get` (ATIP-0046 1.1): the guide's text, or its full material with `full`. */
export const skillsGetAnswer = (
  core: Core,
  catalog: Catalog,
  operation: CatalogOperation,
  validated: Validated,
): AnswerEnvelope => {
  const args = validated.echo;
  const ids = catalog.guides.map((guide) => guide.id);
  const guide = catalog.guides.find((candidate) => candidate.id === args["id"]);
  if (guide === undefined)
    return operationFailure(
      core,
      operation,
      validated,
      failureOf("SKILL_NOT_FOUND", {
        message: "no guide has this id",
        field: "/id",
        expected: ids,
        suggestions: suggest(String(args["id"]), ids),
      }),
    );
  const full = args["full"] === true;
  const data = {
    id: guide.id,
    description: guide.description,
    text: full && guide.full !== undefined ? guide.full : guide.text,
    ...(full ? { full: guide.full !== undefined } : {}),
  };
  return answerOf(core, catalog, operation, validated, { kind: "data", value: data });
};
