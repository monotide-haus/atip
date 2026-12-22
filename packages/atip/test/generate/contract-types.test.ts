/**
 * The client's `Meta` and error types, printed into src/client/contract-types.ts, equal the package's document types
 * (brief F10). `bun run typecheck` checks the lines below: a `false` cannot be assigned to `true`, and each
 * `@ts-expect-error` line must be an error.
 */
import { expect, test } from "bun:test";
import { join } from "node:path";
import type { Hint } from "../../src/client/contract-types.ts";
import type { Meta, WireError } from "../../src/client/index.ts";
import type {
  ErrorObject,
  Hint as DocumentHint,
  Meta as DocumentMeta,
} from "../../src/wire/index.ts";

/** Each assignable to the other with the same member names: assignability alone lets an optional member be missing. */
type Same<A, B> = [A, keyof A] extends [B, keyof B]
  ? [B, keyof B] extends [A, keyof A]
    ? true
    : false
  : false;

type Member<T, K extends keyof T> = NonNullable<T[K]>;
type Item<T> = T extends ReadonlyArray<infer E> ? E : never;

test("the client's Meta and error are the document types", () => {
  const same: [
    Same<Meta, DocumentMeta>,
    Same<Member<Meta, "work">, Member<DocumentMeta, "work">>,
    Same<Member<Meta, "page">, Member<DocumentMeta, "page">>,
    Same<Member<Meta, "truncated">, Member<DocumentMeta, "truncated">>,
    Same<Item<Member<Meta, "warnings">>, Item<Member<DocumentMeta, "warnings">>>,
    Same<Item<Member<Meta, "next">>, Item<Member<DocumentMeta, "next">>>,
    Same<WireError, ErrorObject>,
    Same<Item<Member<WireError, "details">>, Item<Member<ErrorObject, "details">>>,
    Same<Extract<Hint, { operation: string }>, Extract<DocumentHint, { operation: string }>>,
    Same<Exclude<Hint, { operation: string }>, Exclude<DocumentHint, { operation: string }>>,
  ] = [true, true, true, true, true, true, true, true, true, true];
  // @ts-expect-error a member more, optional as it may be, is a difference
  const more: Same<Meta & { readonly added?: string }, DocumentMeta> = true;
  // @ts-expect-error so is a member less
  const less: Same<Omit<WireError, "received">, ErrorObject> = true;
  expect([...same, more, less]).not.toContain(false);
});

test("src/client/contract-types.ts is what scripts/client-types.ts prints", () => {
  const repository = join(import.meta.dir, "../../../..");
  const run = Bun.spawnSync([process.execPath, "scripts/client-types.ts", "--check"], {
    cwd: repository,
  });
  expect(run.stderr.toString()).toBe("");
  expect(run.exitCode).toBe(0);
});
