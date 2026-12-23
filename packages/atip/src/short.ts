/**
 * The short form of a long identifier (ATIP-0056): eight lower-case hexadecimal digits that text shows in its place, and
 * that an argument may accept. Nothing is stored: whoever has the identifier computes them.
 */
import { sha256Hex } from "./plan.ts";

/** A hash, alone or after `sha1:`, `sha256:`, `sha384:` or `sha512:`: the digits of its short form are its own (1.2). */
const HASH = /^(?:sha(?:1|256|384|512):)?([0-9A-Fa-f]{40,})$/;
/** What a caller may give in place of an identifier: eight or more of its digits, in either case (3.1). */
const DIGITS = /^[0-9A-Fa-f]{8,}$/;

/**
 * A long identifier is longer than 16 characters (1.1), counted as code points; a shorter one has no short form. A code
 * point is one or two UTF-16 units, so only a length from 17 to 32 has to be counted.
 */
const isLong = (identifier: string): boolean =>
  identifier.length > 16 && (identifier.length > 32 || [...identifier].length > 16);

/** Every digit a short form of `identifier` can take, the first eight first. */
const digitsOf = (identifier: string): string =>
  HASH.exec(identifier)?.[1]?.toLowerCase() ?? sha256Hex(new TextEncoder().encode(identifier));

/** The short form of `identifier` (1.2); one of at most 16 characters is returned as it is. */
export const shortForm = (identifier: string): string =>
  isLong(identifier) ? digitsOf(identifier).slice(0, 8) : identifier;

/**
 * The short forms of the identifiers one text shows, in their order: where two are alike in eight digits, both have as
 * many more as tell them apart (1.3). One hash written with and without its algorithm is one identifier.
 */
export const shortForms = (identifiers: ReadonlyArray<string>): ReadonlyArray<string> => {
  const digits = identifiers.map((identifier) =>
    isLong(identifier) ? digitsOf(identifier) : undefined,
  );
  return identifiers.map((identifier, at) => {
    const own = digits[at];
    if (own === undefined) return identifier;
    let length = 8;
    digits.forEach((other) => {
      // one digest is one identifier: the same text again, or a hash with and without its algorithm
      if (other === undefined || other === own) return;
      while (length < own.length && other.startsWith(own.slice(0, length))) length++;
    });
    return own.slice(0, length);
  });
};

/** What `matchShort` found. */
export type ShortMatch =
  | { readonly kind: "one"; readonly identifier: string }
  | { readonly kind: "none" }
  /** More than one fits: `expected` holds, for each, digits that tell it from the others (3.3). */
  | { readonly kind: "many"; readonly expected: ReadonlyArray<string> };

/**
 * The identifier among `candidates` that `value` names (3): the one equal to it, else the long one whose digits begin
 * with it. `candidates` are what the caller may see; a tool resolves with this once the input is validated and before a
 * key is reserved or a plan computed (3.2), refuses `many` with `INPUT_INVALID`, reason `INVALID_VALUE` and these
 * `expected`, and answers `none` as it answers an unknown identifier.
 */
export const matchShort = (value: string, candidates: Iterable<string>): ShortMatch => {
  const all = new Set(candidates);
  if (all.has(value)) return { kind: "one", identifier: value };
  if (!DIGITS.test(value)) return { kind: "none" };
  const given = value.toLowerCase();
  const found = [...all].filter(
    (candidate) => isLong(candidate) && digitsOf(candidate).startsWith(given),
  );
  const [first] = found;
  if (first === undefined) return { kind: "none" };
  const digits = digitsOf(first);
  return found.every((candidate) => digitsOf(candidate) === digits)
    ? { kind: "one", identifier: first }
    : { kind: "many", expected: shortForms(found) };
};
