/** The short forms of identifiers (ATIP-0056), with the table of 1.2 as vectors. */
import { expect, test } from "bun:test";
import { matchShort, shortForm, shortForms } from "../src/index.ts";

const COMMIT = "9aa983dacc19048d72431aefe9e3b965a2970fb8";
const DIGEST = "sha256:be4de02cd338c8db350f57add0c605f8fe90627c35ffc74c379c8b24e83b79ff";
const ULID = "01MAHRTKSYFPGMJBTW981AQCCK";
const PREFIXED = "ord_01a29dde-3b1c-7c44-9f0e-5d2b8a7c1e90";
// two commits that are alike in their first eight digits and differ in the ninth
const TWIN = "9aa983da0c19048d72431aefe9e3b965a2970fb8";

test("a hash shows its own digits and any other long identifier those of its SHA-256", () => {
  expect([COMMIT, DIGEST, ULID, PREFIXED].map(shortForm)).toEqual([
    "9aa983da",
    "be4de02c",
    "5ad569a6",
    "c6edb0b7",
  ]);
  expect(shortForm("release-2026-12")).toBe("release-2026-12");
  // only the four named algorithms are dropped from a hash
  expect(shortForm(`sha256:${COMMIT}`)).toBe("9aa983da");
  expect(shortForm(`md5:${COMMIT}`)).not.toBe("9aa983da");
});

test("two identifiers alike in eight digits both show as many as tell them apart", () => {
  expect(shortForms([COMMIT, TWIN, COMMIT, ULID])).toEqual([
    "9aa983dac",
    "9aa983da0",
    "9aa983dac",
    "5ad569a6",
  ]);
});

test("digits name one thing, several or none, and the whole identifier wins", () => {
  const all = [COMMIT, TWIN, ULID];
  expect(matchShort("5AD569A6", all)).toEqual({ kind: "one", identifier: ULID });
  expect(matchShort("9aa983da", all)).toEqual({
    kind: "many",
    expected: ["9aa983dac", "9aa983da0"],
  });
  expect(matchShort("9aa983da0", all)).toEqual({ kind: "one", identifier: TWIN });
  expect(matchShort("5ad569a", all)).toEqual({ kind: "none" });
  expect(matchShort("ffffffff", all)).toEqual({ kind: "none" });
  expect(matchShort("9aa983da", [COMMIT, `sha1:${COMMIT}`])).toEqual({
    kind: "one",
    identifier: COMMIT,
  });
  expect(matchShort("deadbeef", ["deadbeef", `deadbeef${"0".repeat(32)}`])).toEqual({
    kind: "one",
    identifier: "deadbeef",
  });
});

test("length is counted in code points, as the Rust crate counts characters", () => {
  const nine = "\u{1F642}".repeat(9);
  expect(shortForm(nine)).toBe(nine);
  expect(shortForm("\u{1F642}".repeat(17))).toMatch(/^[0-9a-f]{8}$/);
});
