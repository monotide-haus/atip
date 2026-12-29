/**
 * The domain profile of ATIP-0020: which keywords a domain of each value type takes (ATIP-0020 2), the I-Regexp form of a pattern
 * (ATIP-0020 3) and the safe bounds of an integer (ATIP-0019 2). `defineTool` refuses an argument whose domain leaves it at any
 * depth, whatever schema library or author wrote the domain, so that every catalog a tool serves is one a caller can check
 * locally. A library's pattern is first written the profile's way.
 */
import { isJsonObject, type JsonObject } from "./json.ts";
import type { ValueType } from "./operation.ts";

/** The greatest integer an argument states (ATIP-0019 2): 2^53-1, and its negation the least. */
export const SAFE_INTEGER = 9007199254740991;

const NUMERIC = ["minimum", "maximum", "exclusiveMinimum", "exclusiveMaximum", "multipleOf"];
const STRING = ["minLength", "maxLength", "pattern"];
const STRUCTURAL = [
  "type",
  "enum",
  "const",
  "properties",
  "required",
  "additionalProperties",
  "items",
];
/** How many entries a list takes, JSON Schema's own, in a `json` domain alone (ATIP-0020 2, of the minor `2.1`). */
const LIST_BOUNDS = ["minItems", "maxItems"];
const ANNOTATIONS = ["title", "description", "$comment", "format"];

const PROFILE: Readonly<Record<ValueType, ReadonlyArray<string>>> = {
  integer: NUMERIC,
  number: NUMERIC,
  string: STRING,
  path: STRING,
  json: [...NUMERIC, ...STRING, ...STRUCTURAL, ...LIST_BOUNDS],
  boolean: [],
  enum: [],
};

/** The keyword order of a domain, so that one domain is one text whatever library wrote it (format before bounds). */
const ORDER = ["format", ...NUMERIC, ...STRING, "title", "description", "$comment"];
const rank = (key: string): number => (ORDER.includes(key) ? ORDER.indexOf(key) : ORDER.length);

/** A domain of a scalar value type with its keywords in the one order; a `json` domain stands as written. */
export const orderedDomain = (valueType: ValueType, domain: JsonObject): JsonObject =>
  valueType === "json"
    ? domain
    : Object.fromEntries(Object.entries(domain).toSorted(([a], [b]) => rank(a) - rank(b)));

const SINGLE_ESCAPES = new Set([
  "(",
  ")",
  "*",
  "+",
  "-",
  ".",
  "?",
  "[",
  "\\",
  "]",
  "^",
  "n",
  "r",
  "t",
  "{",
  "|",
  "}",
]);
const CATEGORY = /^(L[lmotu]?|M[cen]?|N[dlo]?|P[cdefios]?|Z[lps]?|S[ckmo]?|C[cfno]?)$/;

class PatternProblem extends Error {}

/**
 * Why the body of a domain pattern leaves the I-Regexp syntax (RFC 9485) with the restrictions of ATIP-0020 3: no `|`
 * outside parentheses, no `.`, `^` or `$` outside a character class, no `\-` outside a class, no `&&` or `~~` inside
 * one; besides the general categories, the one binary property `White_Space`. `undefined` when it keeps to it.
 */
const patternBodyProblem = (body: string): string | undefined => {
  const cps = [...body];
  let i = 0;
  const fail = (what: string): never => {
    throw new PatternProblem(`${what} at offset ${i}`);
  };
  const isCategory = (): boolean => cps[i] === "\\" && (cps[i + 1] === "p" || cps[i + 1] === "P");
  const escape = (inClass: boolean): void => {
    if (isCategory()) {
      if (cps[i + 2] !== "{") fail("\\p without {");
      const end = cps.indexOf("}", i + 3);
      if (end < 0) fail("unclosed \\p{");
      const name = cps.slice(i + 3, end).join("");
      if (name !== "White_Space" && !CATEGORY.test(name)) fail(`unknown category ${name}`);
      i = end + 1;
      return;
    }
    const c = cps[i + 1];
    if (c === undefined || !SINGLE_ESCAPES.has(c)) fail(`escape \\${c ?? ""} is not I-Regexp`);
    if (c === "-" && !inClass) fail("\\- outside a character class");
    i += 2;
  };
  const classChar = (): boolean => {
    const c = cps[i];
    if (c === "\\") {
      escape(true);
      return true;
    }
    if (c === undefined || c === "-" || c === "[" || c === "]") return false;
    if ((c === "&" || c === "~") && cps[i + 1] === c)
      fail(`${c}${c} in a character class (a set operation in Rust)`);
    i++;
    return true;
  };
  const charClass = (): void => {
    i++;
    if (cps[i] === "^") i++;
    let items = 0;
    if (cps[i] === "-") {
      i++;
      items++;
    }
    while (cps[i] !== "]") {
      if (cps[i] === undefined) fail("unclosed [");
      if (isCategory()) escape(true);
      else if (cps[i] === "-" && cps[i + 1] === "]") i++;
      else {
        if (!classChar()) fail(`${cps[i]} in a character class`);
        if (cps[i] === "-" && cps[i + 1] !== "]") {
          i++;
          if (isCategory() || !classChar()) fail("bad range");
        }
      }
      items++;
    }
    if (items === 0) fail("empty character class");
    i++;
  };
  const digits = (): void => {
    if (!/[0-9]/.test(cps[i] ?? "")) fail("quantifier without digits");
    while (/[0-9]/.test(cps[i] ?? "")) i++;
  };
  const quantifier = (): void => {
    const c = cps[i];
    if (c === "*" || c === "+" || c === "?") i++;
    else if (c === "{") {
      i++;
      digits();
      if (cps[i] === ",") {
        i++;
        if (/[0-9]/.test(cps[i] ?? "")) digits();
      }
      if (cps[i] !== "}") fail("unclosed {");
      i++;
    }
  };
  const branch = (depth: number): void => {
    while (i < cps.length && cps[i] !== "|" && cps[i] !== ")") {
      const c = cps[i] ?? "";
      if (c === "(") {
        i++;
        alternatives(depth + 1);
        if (cps[i] !== ")") fail("unclosed (");
        i++;
      } else if (c === "[") charClass();
      else if (c === "\\") escape(false);
      else if (c === ".") fail(". outside a character class");
      else if (c === "^" || c === "$") fail(`${c} outside a character class`);
      else if ("*+?{}]".includes(c)) fail(`${c} without an atom`);
      else i++;
      quantifier();
    }
  };
  const alternatives = (depth: number): void => {
    branch(depth);
    while (cps[i] === "|") {
      if (depth === 0) fail("| outside parentheses");
      i++;
      branch(depth);
    }
  };
  try {
    alternatives(0);
    if (i < cps.length) fail(`unmatched ${cps[i]}`);
  } catch (error) {
    if (error instanceof PatternProblem) return error.message;
    throw error;
  }
  return undefined;
};

/**
 * A pattern a schema library published, in the profile's spelling, with the same meaning: `\d` as `[0-9]` and a group
 * `(?:` as `(`; and without the `^(?:…)` Effect puts around the whole pattern of a sticky `RegExp`. Nothing else changes.
 */
export const profilePattern = (pattern: string): string => {
  const source =
    pattern.startsWith("^(?:^") && pattern.endsWith("$)") ? pattern.slice(4, -1) : pattern;
  let inClass = false;
  return source.replace(/\\[\s\S]|\(\?:|\[|\]/g, (token) => {
    if (token === "\\d") return inClass ? "0-9" : "[0-9]";
    if (token === "(?:") return inClass ? token : "(";
    if (token === "[") inClass = true;
    else if (token === "]") inClass = false;
    return token;
  });
};

/** The member of an argument a refusal is about, as words before the reason; nothing for the argument itself. */
export const memberNamed = (member: string): string =>
  member === "" ? "" : `member ${member.replace(/^\./, "")}: `;

const UNION =
  "a union has no domain: use Schema.optionalKey or Schema.Finite where they fit, else hand-write a domain";
const LIST = "make it a validator";
const KEYS = "write an object with those members, or make it a validator";

/** What to write instead of a keyword the profile leaves out. */
const ADVICE: Readonly<Record<string, string>> = {
  anyOf: UNION,
  oneOf: UNION,
  prefixItems: LIST,
  uniqueItems: LIST,
  propertyNames: KEYS,
  patternProperties: KEYS,
  allOf: "write one pattern",
  contentEncoding: "take a string",
};

/** The domains directly inside the member `key` of a `json` domain, each with the words of where it stands. */
const domainsIn = (key: string, value: unknown): ReadonlyArray<readonly [string, unknown]> =>
  key === "properties" && isJsonObject(value)
    ? Object.entries(value).map(([name, child]) => [`.${name}`, child] as const)
    : key === "items"
      ? [["[]", value]]
      : key === "additionalProperties"
        ? [["[member]", value]]
        : [];

/** Whether a domain states how many entries a list takes, at any depth: what only a tool of the minor `2.1` declares. */
export const boundsAList = (domain: unknown): boolean =>
  isJsonObject(domain) &&
  Object.entries(domain).some(
    ([key, value]) =>
      LIST_BOUNDS.includes(key) || domainsIn(key, value).some(([, child]) => boundsAList(child)),
  );

/**
 * Why a domain leaves the profile of its value type (ATIP-0020 2 and 3, ATIP-0019 2), at the first member that does, or
 * `undefined`.
 */
export const domainProblem = (
  valueType: ValueType,
  domain: JsonObject,
  member = "",
): string | undefined => {
  const at = (why: string): string => `${memberNamed(member)}${why}`;
  for (const [key, value] of Object.entries(domain)) {
    if (ANNOTATIONS.includes(key)) continue;
    if (!PROFILE[valueType].includes(key)) {
      const advice = ADVICE[key];
      return at(
        `the domain keyword ${key} is outside the profile of a ${valueType} argument (ATIP-0020 2)${advice === undefined ? "" : `; ${advice}`}`,
      );
    }
    if (key === "pattern") {
      const pattern = String(value);
      const body =
        pattern.length >= 2 && pattern.startsWith("^") && pattern.endsWith("$")
          ? pattern.slice(1, -1)
          : undefined;
      const problem = body === undefined ? "is not ^…$" : patternBodyProblem(body);
      if (problem !== undefined)
        return at(
          `the pattern ${pattern} ${problem} (ATIP-0020 3); write a whole ^…$ pattern in the profile, or make it a validator`,
        );
    }
    if (NUMERIC.includes(key) && (typeof value !== "number" || !Number.isFinite(value)))
      return at(`${key} is no finite number (ATIP-0019 2)`);
    if (key === "multipleOf" && !(typeof value === "number" && value > 0))
      return at("multipleOf is positive (ATIP-0020 2)");
    if (
      LIST_BOUNDS.includes(key) &&
      !(typeof value === "number" && Number.isSafeInteger(value) && value >= 0)
    )
      return at(`${key} is no non-negative integer (ATIP-0020 2)`);
    if (
      valueType === "integer" &&
      NUMERIC.includes(key) &&
      key !== "multipleOf" &&
      typeof value === "number" &&
      Math.abs(value) > SAFE_INTEGER
    )
      return at(`the integer bound ${key} ${String(value)} is outside ±(2^53-1) (ATIP-0019 2)`);
    if (
      (key === "enum" || key === "const") &&
      [value].flat().some((item) => typeof item === "object" && item !== null)
    )
      return at(`${key} takes scalar values only (ATIP-0020 2)`);
    if (valueType !== "json") continue;
    for (const [segment, child] of domainsIn(key, value)) {
      const problem = isJsonObject(child)
        ? domainProblem("json", child, member + segment)
        : undefined;
      if (problem !== undefined) return problem;
    }
  }
  return undefined;
};
