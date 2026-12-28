/**
 * The plan digest of a destructive operation (ATIP-0041 1.2): `sha256:` and the lower-case hex SHA-256 of the plan's RFC
 * 8785 (JCS) canonical JSON. Computed here, synchronously and without I/O, so the package runs anywhere a tool does.
 */

import { isString, writeSorted } from "./json.ts";

/** `sha256:` and 64 lower-case hex digits: the form ATIP-0041 1.2 recommends and {@link planDigest} computes. */
export const PLAN_DIGEST_PATTERN = "^sha256:[0-9a-f]{64}$";

const canonicalNumber = (value: number): string => {
  if (!Number.isFinite(value))
    throw new TypeError(`a plan holds only finite numbers, not ${value}`);
  // ECMAScript's Number::toString is the JCS number form (RFC 8785 §3.2.2.3); -0 is 0
  return Object.is(value, -0) ? "0" : String(value);
};

const canonicalScalar = (value: unknown): string => {
  if (value === null || typeof value === "boolean" || isString(value)) return JSON.stringify(value);
  if (typeof value === "number") return canonicalNumber(value);
  throw new TypeError(`a plan holds only JSON values, not a ${typeof value}`);
};

/**
 * A JSON value as its RFC 8785 canonical text: object members sorted by their names' UTF-16 code units, no
 * whitespace, strings and numbers serialised as ECMAScript's `JSON.stringify` does. A member whose value is
 * `undefined` is absent, as in JSON; anything that is no JSON value (a function, a bigint, NaN) is refused.
 */
export const canonicalJson = (value: unknown): string => writeSorted(value, canonicalScalar);

/** SHA-256's round constants: the first 32 bits of the fractional parts of the cube roots of the first 64 primes. */
const K = Uint32Array.from([
  0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
  0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
  0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
  0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
  0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
  0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
  0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
  0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
]);

const rotr = (x: number, n: number): number => (x >>> n) | (x << (32 - n));

/**
 * The SHA-256 of bytes (FIPS 180-4) as lower-case hex: computed here, synchronously and without I/O, so the package
 * runs anywhere a tool does.
 */
export const sha256Hex = (bytes: Uint8Array): string => {
  const bitLength = bytes.length * 8;
  const padded = new Uint8Array(((bytes.length + 9 + 63) >> 6) << 6);
  padded.set(bytes);
  padded[bytes.length] = 0x80;
  const view = new DataView(padded.buffer);
  view.setUint32(padded.length - 8, Math.floor(bitLength / 0x100000000));
  view.setUint32(padded.length - 4, bitLength >>> 0);
  const h = Uint32Array.from([
    0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
  ]);
  const w = new Uint32Array(64);
  for (let offset = 0; offset < padded.length; offset += 64) {
    for (let t = 0; t < 16; t++) w[t] = view.getUint32(offset + t * 4);
    for (let t = 16; t < 64; t++) {
      const a = w[t - 15] ?? 0;
      const b = w[t - 2] ?? 0;
      const s0 = rotr(a, 7) ^ rotr(a, 18) ^ (a >>> 3);
      const s1 = rotr(b, 17) ^ rotr(b, 19) ^ (b >>> 10);
      w[t] = ((w[t - 16] ?? 0) + s0 + (w[t - 7] ?? 0) + s1) >>> 0;
    }
    let [a, b, c, d, e, f, g, hh] = [
      h[0] ?? 0,
      h[1] ?? 0,
      h[2] ?? 0,
      h[3] ?? 0,
      h[4] ?? 0,
      h[5] ?? 0,
      h[6] ?? 0,
      h[7] ?? 0,
    ];
    for (let t = 0; t < 64; t++) {
      const t1 =
        (hh +
          (rotr(e, 6) ^ rotr(e, 11) ^ rotr(e, 25)) +
          ((e & f) ^ (~e & g)) +
          (K[t] ?? 0) +
          (w[t] ?? 0)) >>>
        0;
      const t2 = ((rotr(a, 2) ^ rotr(a, 13) ^ rotr(a, 22)) + ((a & b) ^ (a & c) ^ (b & c))) >>> 0;
      [hh, g, f, e, d, c, b, a] = [g, f, e, (d + t1) >>> 0, c, b, a, (t1 + t2) >>> 0];
    }
    const next = [a, b, c, d, e, f, g, hh];
    for (let i = 0; i < 8; i++) h[i] = ((h[i] ?? 0) + (next[i] ?? 0)) >>> 0;
  }
  return Array.from(h, (word) => word.toString(16).padStart(8, "0")).join("");
};

/**
 * The digest of a plan (ATIP-0041 1.2): `sha256:` and the hex SHA-256 of its canonical JSON. A plan holds every input that
 * determines its effects (the arguments, the target state), so a changed state gives another digest.
 */
export const planDigest = (plan: unknown): string =>
  `sha256:${sha256Hex(new TextEncoder().encode(canonicalJson(plan)))}`;
