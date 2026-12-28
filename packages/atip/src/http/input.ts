/**
 * The text forms of a request outside its body: the query string's control arguments (ATIP-0037 3.1) and the
 * `Idempotency-Key` header.
 */
import { splitFieldList } from "../fields.ts";
import type { Json } from "../json.ts";

/** An RFC 9651 Structured Field String, unquoted; `undefined` when the value is not one. */
export const sfString = (value: string): string | undefined => {
  const match = /^"((?:[\x20\x21\x23-\x5B\x5D-\x7E]|\\["\\])*)"$/u.exec(value.trim());
  return match === null ? undefined : (match[1] as string).replace(/\\(["\\])/gu, "$1");
};

/** A percent-decoded path or query piece; `undefined` when it is not UTF-8 percent-encoding. */
export const decodeSegmentOrUndefined = (segment: string | undefined): string | undefined => {
  if (segment === undefined) return undefined;
  try {
    return decodeURIComponent(segment);
  } catch {
    return undefined;
  }
};

/** A query value percent-decoded once (RFC 3986: `+` is a plus sign); `undefined` when the encoding is invalid. */
export const decodeQueryValue = (text: string): string | undefined =>
  decodeSegmentOrUndefined(text);

/** A control argument's value from its URL text form (ATIP-0037 3.1); `undefined` for a syntax error. */
export const controlValue = (name: string, text: string): Json | undefined => {
  if (name === "limit") {
    if (!/^(0|[1-9][0-9]*)$/u.test(text)) return undefined;
    const value = Number(text);
    return Number.isSafeInteger(value) ? value : undefined;
  }
  if (name === "all" || name === "commit")
    return text === "true" ? true : text === "false" ? false : undefined;
  if (name === "fields")
    return text === "" ? [""] : ([...(splitFieldList(text) ?? [text])] as Array<Json>);
  return text;
};
