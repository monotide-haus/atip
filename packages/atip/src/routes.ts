/**
 * HTTP routes (ATIP-0037 1, 2): the path of every operation under the surface segment, its methods, and the
 * resolution of a request path to the operations of one route. The OpenAPI document, the adapter and the step renderer
 * all read routes from here.
 */
import { FindMyWay, type HttpMethod } from "effect/http";
import type { Catalog, CatalogOperation } from "./catalog.ts";
import { isItemOperation } from "./catalog/declared.ts";
import type { CollectionDocument } from "./catalog/documents.ts";
import { percentDecoded } from "./http/input.ts";
import type { JsonObject } from "./json.ts";
import { ID_PATTERN, STANDARD_VERBS, splitId } from "./operation.ts";

const ID = new RegExp(ID_PATTERN, "u");

/** A path segment: a literal, or the `id` or `parent` argument. */
export type RouteSegment = { readonly literal: string } | { readonly param: "id" | "parent" };

/** The control arguments that travel in the query string, in their order (ATIP-0037 Table T2). */
export const CONTROL_ORDER: ReadonlyArray<string> = [
  "commit",
  "planDigest",
  "limit",
  "cursor",
  "all",
  "fields",
];
/** The order of `Allow` (ATIP-0037 2.2). */
export const METHOD_ORDER: ReadonlyArray<HttpMethod.HttpMethod> = [
  "GET",
  "HEAD",
  "QUERY",
  "POST",
  "PATCH",
  "DELETE",
  "OPTIONS",
];

const collectionOf = (catalog: Catalog, name: string | undefined): CollectionDocument | undefined =>
  name === undefined ? undefined : catalog.collections.get(name);

/** Whether an operation of the catalog acts on one item. */
export const onItem = (catalog: Catalog, operation: CatalogOperation): boolean => {
  const id = operation.document.operation;
  return isItemOperation(id, operation.document.on, collectionOf(catalog, splitId(id).collection));
};

/** The segments after the base of an operation's path (ATIP-0037 1.2): surface, parent, collection, id, verb. */
export const routeSegments = (
  catalog: Catalog,
  operation: CatalogOperation,
): ReadonlyArray<RouteSegment> => {
  const { collection, verb } = splitId(operation.document.operation);
  const segments: Array<RouteSegment> = [{ literal: catalog.surface }];
  if (collection === undefined) return [...segments, { literal: verb }];
  const parent = collectionOf(catalog, collection)?.parent;
  if (parent !== undefined) segments.push({ literal: parent }, { param: "parent" });
  segments.push({ literal: collection });
  if (onItem(catalog, operation)) segments.push({ param: "id" });
  if (!STANDARD_VERBS.includes(verb)) segments.push({ literal: verb });
  return segments;
};

/** The route's template, `/v1/members/{id}`. */
export const routeTemplate = (segments: ReadonlyArray<RouteSegment>): string =>
  `/${segments.map((segment) => ("literal" in segment ? segment.literal : `{${segment.param}}`)).join("/")}`;

/**
 * The arguments that never travel in an operation's body (ATIP-0037 Table T2): the controls, the idempotency key,
 * and its path parameters: `parent` of a nested collection, `id` only on an item (on `create` or a collection action
 * a client-chosen `id` is an ordinary body argument, ATIP-0018 1.5).
 */
export const bodyless = (catalog: Catalog, operation: CatalogOperation): ReadonlyArray<string> => [
  ...CONTROL_ORDER,
  "idempotencyKey",
  ...routeSegments(catalog, operation).flatMap((segment) =>
    "param" in segment ? [segment.param] : [],
  ),
];

/** The arguments of an operation that travel in the JSON body (ATIP-0037 Table T2). */
const bodyArguments = (
  catalog: Catalog,
  operation: CatalogOperation,
): ReadonlyArray<CatalogOperation["arguments"][number]> => {
  const outside = bodyless(catalog, operation);
  return operation.arguments.filter((argument) => !outside.includes(argument.name));
};

/** The methods of an operation, in the order of `Allow` (ATIP-0037 2.1). */
export const operationMethods = (
  catalog: Catalog,
  operation: CatalogOperation,
): ReadonlyArray<HttpMethod.HttpMethod> => {
  const verb = splitId(operation.document.operation).verb;
  if (operation.document.effect === "read") {
    const body = bodyArguments(catalog, operation);
    return [
      ...(body.some((argument) => argument.required === true) ? [] : (["GET", "HEAD"] as const)),
      ...(body.length > 0 ? (["QUERY"] as const) : []),
    ];
  }
  return [verb === "update" ? "PATCH" : verb === "delete" ? "DELETE" : "POST"];
};

/** One route: its operations (a read and an action may share none; reads of one path may not either), its parameters. */
export interface Route {
  readonly operations: ReadonlyArray<CatalogOperation>;
  readonly segments: ReadonlyArray<RouteSegment>;
  /** The operation each method calls; `OPTIONS` calls none. */
  readonly byMethod: ReadonlyMap<string, CatalogOperation>;
  /** Every method of the route, `OPTIONS` last, in the order of `Allow`. */
  readonly methods: ReadonlyArray<HttpMethod.HttpMethod>;
}

/** The routes of a catalog, in tree order of their first operation. */
export const routes = (catalog: Catalog): ReadonlyArray<Route> => {
  const byTemplate = new Map<
    string,
    { operations: Array<CatalogOperation>; segments: ReadonlyArray<RouteSegment> }
  >();
  for (const operation of catalog.operations.values()) {
    const segments = routeSegments(catalog, operation);
    const template = routeTemplate(segments);
    const found = byTemplate.get(template);
    if (found === undefined) byTemplate.set(template, { operations: [operation], segments });
    else found.operations.push(operation);
  }
  return [...byTemplate.values()].map(({ operations, segments }) => {
    const byMethod = new Map<string, CatalogOperation>();
    for (const operation of operations)
      for (const method of operationMethods(catalog, operation))
        if (!byMethod.has(method)) byMethod.set(method, operation);
    return {
      operations,
      segments,
      byMethod,
      methods: METHOD_ORDER.filter((method) => method === "OPTIONS" || byMethod.has(method)),
    };
  });
};

/** What a request path names: one route with its `id` and `parent`, a discovery document, or nothing. */
export type ResolvedPath =
  | { readonly kind: "route"; readonly route: Route; readonly params: JsonObject }
  | { readonly kind: "required" }
  | { readonly kind: "not-found" }
  | { readonly kind: "openapi" }
  | { readonly kind: "api-catalog" }
  | { readonly kind: "error-entry"; readonly code: string };

/**
 * Resolves a request path to one route (ATIP-0037 1.3): a literal segment wins over an `id` or `parent`. `catalog` is the
 * one served on HTTP (`tool.catalog("http")`) and `base` the path it is served under, `""` at the root. The base and the
 * surface are taken as they are written, and each segment after them is decoded once. A path is resolved before its
 * method is looked at, which has answers of its own, so the router holds every route under one method.
 */
export const routeResolver = (catalog: Catalog, base: string): ((path: string) => ResolvedPath) => {
  type Params = Readonly<Record<string, string | undefined>>;
  const router = FindMyWay.make<(params: Params) => ResolvedPath>({
    ...FindMyWay.strictConfig,
    decodeStaticPath: true,
    // the grammar of an id bounds it, with an answer of its own
    maxParamLength: Number.POSITIVE_INFINITY,
  });
  const on = (path: string, resolved: (params: Params) => ResolvedPath) =>
    router.on("GET", `/${path}`, resolved);
  on("openapi.json", () => ({ kind: "openapi" }));
  on("schema/errors/:code", (params) => ({
    kind: "error-entry",
    code: params["code"] ?? "",
  }));
  for (const route of routes(catalog))
    on(
      route.segments
        .slice(1)
        .map((segment) => ("literal" in segment ? segment.literal : `:${segment.param}`))
        .join("/"),
      (params) => ({
        kind: "route",
        route,
        params: Object.fromEntries(
          Object.entries(params).flatMap(([name, value]) =>
            value === undefined ? [] : [[name, value]],
          ),
        ),
      }),
    );
  const surface = `${base}/${catalog.surface}`;
  const required = [base, `${base}/`, surface, `${surface}/`];
  return (path) => {
    if (path === "/.well-known/api-catalog") return { kind: "api-catalog" };
    if (required.includes(path)) return { kind: "required" };
    const found = path.startsWith(`${surface}/`)
      ? router.find("GET", path.slice(surface.length))
      : undefined;
    // the router takes an empty segment for a parameter; it names nothing
    if (found === undefined || Object.values(found.params).includes(""))
      return { kind: "not-found" };
    return found.handler(found.params);
  };
};

/** Where a path that matches no route stopped resolving (ATIP-0037 1.3). */
export interface Unresolved {
  /** The deepest collection it resolved: a collection, then after an item `id` a child collection of it. */
  readonly collection?: string;
  /**
   * Whether every segment could stand in a route of that collection: none empty or undecodable, and no item `id` that
   * is the verb of an action on the collection. A clean path names a route the collection does not have.
   */
  readonly clean: boolean;
}

/** The deepest collection a path that matches no route resolved before the segment that matched nothing (ATIP-0037 1.3). */
export const unresolvedPrefix = (catalog: Catalog, base: string, path: string): Unresolved => {
  const parts = path.startsWith(`${base}/`) ? path.slice(base.length).split("/").slice(1) : [];
  if (parts[0] !== catalog.surface) return { clean: false };
  const segments = parts.slice(1);
  // a segment that is empty or no UTF-8 names nothing
  const decoded = segments.map((segment) => (segment === "" ? undefined : percentDecoded(segment)));
  let deepest: string | undefined;
  for (let index = 0; ; index += 2) {
    const name = decoded[index];
    const collection = collectionOf(catalog, name);
    if (name === undefined || collection === undefined || collection.parent !== deepest) break;
    deepest = name;
    if (index + 1 >= segments.length) break;
    const id = decoded[index + 1];
    if (id === undefined || catalog.operations.get(`${name}.${id}`)?.document.on === "collection")
      return { collection: name, clean: false };
  }
  return {
    ...(deepest === undefined ? {} : { collection: deepest }),
    clean: !decoded.includes(undefined),
  };
};

/** A path segment: `encodeURIComponent` but for `:` and `@`, which RFC 3986 3.3 allows in a segment (`pchar`) and ATIP-0018 1.4 admits in an `id`. */
export const encodeSegment = (value: string): string =>
  encodeURIComponent(value).replace(/%3A/g, ":").replace(/%40/g, "@");

/** The path of a step's request (ATIP-0037 4 step 2), after the base. */
export const renderPath = (
  catalog: Catalog,
  operation: CatalogOperation,
  args: JsonObject,
): string =>
  routeSegments(catalog, operation)
    .map(
      (segment) =>
        `/${encodeSegment("literal" in segment ? segment.literal : String(args[segment.param]))}`,
    )
    .join("");

/**
 * Why a step's `id` or `parent` cannot travel in its operation's path (ATIP-0037 4 step 1), or `undefined`: a
 * parameter the path needs and the step lacks, a value outside `ID_PATTERN`, a dot-segment, or the verb of an
 * `on: "collection"` action on the collection the segment follows, which the server would resolve to that action
 * (ATIP-0018 1.3 R2).
 */
export const pathParamFailure = (
  catalog: Catalog,
  operation: CatalogOperation,
  args: JsonObject,
): string | undefined => {
  const segments = routeSegments(catalog, operation);
  for (const [index, segment] of segments.entries()) {
    if (!("param" in segment)) continue;
    const value = args[segment.param];
    if (value === undefined) return `the path needs ${segment.param}, which the step does not give`;
    if (typeof value !== "string" || !ID.test(value) || value === "." || value === "..")
      return `${segment.param} ${JSON.stringify(value)} cannot travel in a URL path`;
    // the segment before a parameter is the literal of the collection it belongs to
    const owner = segments[index - 1];
    if (
      owner !== undefined &&
      "literal" in owner &&
      catalog.operations.get(`${owner.literal}.${value}`)?.document.on === "collection"
    )
      return `${segment.param} ${JSON.stringify(value)} is the verb of an action on ${owner.literal}, which its path would name instead`;
  }
  return undefined;
};
