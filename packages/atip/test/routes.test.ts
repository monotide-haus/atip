/**
 * The routes of the HTTP binding, one by one (ATIP-0037 1.3, 2.2): which path reaches which operations, what a method
 * the route does not take is answered, and what matches nothing. `Allow` of an OPTIONS names a route's methods, so a
 * path is told from its neighbours without running anything.
 */
import { describe, expect, test } from "bun:test";
import { fetchHandler, toWebHandler, type JsonObject, type Observation } from "../src/index.ts";
import { acme } from "./acme.ts";
import { told } from "./support.ts";

const seen: Array<Observation> = [];
const http = toWebHandler(
  fetchHandler(acme(), { base: "/api", observe: told((event) => void seen.push(event)) }),
);
const ask = async (method: string, path: string, init: RequestInit = {}) => {
  const response = await http(new Request(`https://acme.example${path}`, { method, ...init }));
  const text = await response.text();
  return {
    status: response.status,
    allow: response.headers.get("allow"),
    text,
    error: text === "" ? undefined : ((JSON.parse(text) as JsonObject)["error"] as JsonObject),
    operation: seen.at(-1)?.operation,
  };
};

/** Every route of acme with its `Allow`; `{id}` and `{parent}` stand for any value. */
const ROUTES: Readonly<Record<string, string>> = {
  "/api/v1/build": "POST, OPTIONS",
  "/api/v1/pages/{parent}/comments": "GET, HEAD, POST, OPTIONS",
  "/api/v1/deploys": "POST, OPTIONS",
  "/api/v1/deploys/{id}": "GET, HEAD, QUERY, OPTIONS",
  "/api/v1/deploys/history": "QUERY, OPTIONS",
  "/api/v1/filters/test": "QUERY, OPTIONS",
  "/api/v1/members": "QUERY, POST, OPTIONS",
  "/api/v1/members/{id}": "GET, HEAD, QUERY, PATCH, DELETE, OPTIONS",
  "/api/v1/members/export": "QUERY, OPTIONS",
  "/api/v1/members/find": "QUERY, OPTIONS",
  "/api/v1/members/purge": "POST, OPTIONS",
  "/api/v1/members/roster": "QUERY, OPTIONS",
  "/api/v1/members/select": "QUERY, OPTIONS",
  "/api/v1/members/{id}/tag": "POST, OPTIONS",
  "/api/v1/pages/{id}/label": "POST, OPTIONS",
  "/api/v1/pages/recent": "GET, HEAD, OPTIONS",
  "/api/v1/quota": "GET, HEAD, OPTIONS",
  "/api/v1/schema": "GET, HEAD, QUERY, OPTIONS",
  "/api/v1/skills/{id}": "GET, HEAD, QUERY, OPTIONS",
  "/api/v1/skills": "GET, HEAD, OPTIONS",
  "/api/v1/users": "GET, HEAD, QUERY, OPTIONS",
  "/api/v1/openapi.json": "GET, HEAD, OPTIONS",
  "/api/v1/schema/errors/{id}": "GET, HEAD, OPTIONS",
  "/.well-known/api-catalog": "GET, HEAD, OPTIONS",
};
const at = (template: string, value: string) => template.replace(/\{(id|parent)\}/u, value);

describe("each route", () => {
  for (const [template, allow] of Object.entries(ROUTES)) {
    const path = at(template, "x1");

    test(`${template} answers OPTIONS 204 with its Allow`, async () => {
      expect(await ask("OPTIONS", path)).toMatchObject({ status: 204, allow, text: "" });
    });

    test(`${template} answers a method it does not take 405 with the same Allow, an unknown one too`, async () => {
      for (const method of ["PUT", "PROPFIND", "X-ANY"])
        expect(await ask(method, path)).toMatchObject({
          status: 405,
          allow,
          error: { code: "INPUT_INVALID", reason: "SYNTAX" },
          operation: undefined,
        });
    });

    test(`${template} takes HEAD where it takes GET, without a body`, async () => {
      const head = await ask("HEAD", path);
      const get = await ask("GET", path);
      expect(head.status).toBe(get.status);
      expect(head.operation).toBe(get.operation);
      if (allow.includes("HEAD")) expect(head).toMatchObject({ allow: null, text: "" });
      else expect(head).toMatchObject({ status: 405, allow, text: "" });
    });

    test(`${template} matches neither with a slash after it, before it nor inside it`, async () => {
      const slash = path.lastIndexOf("/");
      for (const wrong of [
        `${path}/`,
        `${path}//`,
        `/${path}`,
        `${path.slice(0, slash)}/${path.slice(slash)}`,
      ])
        expect(await ask("OPTIONS", wrong)).toMatchObject({
          status: 404,
          allow: null,
          error: { code: "OPERATION_NOT_FOUND" },
        });
    });
  }

  test("the table holds every route of the OpenAPI document", () => {
    const paths = Object.keys(acme().openApi()["paths"] as JsonObject);
    const documented = Object.keys(ROUTES).filter(
      (path) => !/openapi\.json|well-known|schema\/errors/u.test(path),
    );
    expect(paths.map((path) => `/api${path}`).toSorted()).toEqual(documented.toSorted());
  });
});

describe("which route wins", () => {
  const allowOf = async (path: string) => (await ask("OPTIONS", path)).allow;

  test("a word wins over an id in the same place, whichever is declared first", async () => {
    expect(await allowOf("/api/v1/deploys/history")).toBe(
      ROUTES["/api/v1/deploys/history"] as string,
    );
    for (const beside of ["histor", "historyy", "x"])
      expect(await allowOf(`/api/v1/deploys/${beside}`)).toBe(
        ROUTES["/api/v1/deploys/{id}"] as string,
      );
  });

  test("a word is told by its letters: another case is another word", async () => {
    expect((await ask("OPTIONS", "/api/v1/Members")).status).toBe(404);
    expect((await ask("OPTIONS", "/api/v1/members/7/Tag")).status).toBe(404);
    expect(await allowOf("/api/v1/deploys/History")).toBe(ROUTES["/api/v1/deploys/{id}"] as string);
  });

  test("a word that leads nowhere is the id of a longer route", async () => {
    expect(await allowOf("/api/v1/pages/recent/label")).toBe(
      ROUTES["/api/v1/pages/{id}/label"] as string,
    );
    expect(await allowOf("/api/v1/pages/recent/comments")).toBe(
      ROUTES["/api/v1/pages/{parent}/comments"] as string,
    );
  });

  test("the entry of an error wins over what else begins with schema", async () => {
    const entry = await ask("GET", "/api/v1/schema/errors/INTERNAL");
    expect(entry.status).toBe(200);
    expect(JSON.parse(entry.text)).toMatchObject({
      data: { kind: "error", error: { code: "INTERNAL" } },
    });
  });
});

describe("encoded segments", () => {
  test("each segment is decoded once, a word of the route too", async () => {
    for (const [path, template] of [
      ["/api/v1/%6Dembers", "/api/v1/members"],
      ["/api/v1/members/%37", "/api/v1/members/{id}"],
      ["/api/v1/members/7/%74ag", "/api/v1/members/{id}/tag"],
      ["/api/v1/deploys/%68istory", "/api/v1/deploys/history"],
      ["/api/v1/openapi%2Ejson", "/api/v1/openapi.json"],
      ["/api/v1/schema/%65rrors/INTERNAL", "/api/v1/schema/errors/{id}"],
    ] as const)
      expect(await ask("OPTIONS", path)).toMatchObject({
        status: 204,
        allow: ROUTES[template] as string,
      });
  });

  test("an encoded separator belongs to its segment", async () => {
    for (const id of ["a%2Fb", "a%2fb", "a%3Fb", "a%23b", "a;b", "a%3Bb", "a%252Fb", "%2541"])
      expect(await ask("OPTIONS", `/api/v1/members/${id}`)).toMatchObject({
        status: 204,
        allow: ROUTES["/api/v1/members/{id}"] as string,
      });
    expect((await ask("OPTIONS", "/api/v1/members%2F7")).status).toBe(404);
    expect((await ask("OPTIONS", "/api/v1/members;v=1")).status).toBe(404);
  });

  test("an id is decoded once: twice encoded, it still holds a %, which no id does", async () => {
    for (const id of ["a%3Ab%40c", "a:b@c"])
      expect((await ask("GET", `/api/v1/deploys/${id}`)).error).toMatchObject({
        code: "DEPLOYMENT_NOT_FOUND",
        message: "no deployment has the identifier a:b@c",
      });
    expect((await ask("GET", "/api/v1/deploys/a%253Ab")).error).toMatchObject({
      code: "INPUT_INVALID",
      field: "/id",
    });
  });

  test("a segment that is no UTF-8 matches nothing", async () => {
    for (const path of ["members/%FF", "members/%C3", "%FF", "members/%E0%A4%A/tag"])
      expect((await ask("OPTIONS", `/api/v1/${path}`)).status).toBe(404);
  });

  test("the base and the surface are taken as they are written", async () => {
    for (const path of [
      "/%61pi/v1/members",
      "/api/%761/members",
      "/api/v2/members",
      "/apix/v1/members",
    ])
      expect((await ask("OPTIONS", path)).status).toBe(404);
  });

  test("an id is not cut or refused for its length by the route", async () => {
    const { status, error } = await ask("GET", `/api/v1/deploys/${"a".repeat(3000)}`);
    expect([status, error?.["code"]]).not.toContain("OPERATION_NOT_FOUND");
    expect((await ask("OPTIONS", `/api/v1/deploys/${"a".repeat(3000)}`)).status).toBe(204);
  });
});

describe("a path that names no operation", () => {
  test("the base and the surface are OPERATION_REQUIRED, whatever the method", async () => {
    for (const path of ["/api", "/api/", "/api/v1", "/api/v1/"])
      for (const method of ["GET", "POST", "OPTIONS", "X-ANY"])
        expect(await ask(method, path)).toMatchObject({
          status: 400,
          allow: null,
          error: { code: "OPERATION_REQUIRED" },
        });
  });

  test("any other is 404 with the operations of the deepest collection it reached, whatever the method", async () => {
    for (const [path, first] of [
      ["members/7/nope", "members."],
      ["members/7/tag/x", "members."],
      ["pages/3/comments/9/nope", "comments."],
      ["pages/3/comments/9", "comments."],
      ["pages/3", "pages."],
      ["filters", "filters."],
      ["quota/x", "quota."],
    ] as const)
      for (const method of ["GET", "X-ANY"]) {
        const { status, error } = await ask(method, `/api/v1/${path}`);
        expect(status).toBe(404);
        const expected = error?.["expected"] as ReadonlyArray<string>;
        expect(expected.every((id) => id.startsWith(first))).toBe(true);
      }
    expect((await ask("GET", "/api/v1/nope")).error?.["expected"]).toContain("members");
    expect((await ask("GET", "/")).status).toBe(404);
  });

  test("a member of every object is no route", async () => {
    for (const name of ["__proto__", "constructor", "toString", "members/__proto__/toString"])
      expect((await ask("OPTIONS", `/api/v1/${name}`)).status).toBe(404);
  });
});

test("a cursor is read whole: skills.list skips no character of one it did not print", async () => {
  expect((await ask("GET", "/api/v1/skills?cursor=c2tpbGw6MA")).status).toBe(200);
  for (const cursor of ["c2tp!bGw6MA", "c2tpbGw6MA!", "c2tpbGw6MA%20"])
    expect((await ask("GET", `/api/v1/skills?cursor=${cursor}`)).error).toMatchObject({
      code: "CURSOR_INVALID",
      field: "/cursor",
    });
});
