/**
 * A request body read under two bounds: its deadline (ATIP-0038 2.1) and `input.maxBytes` (4.4).
 */
/** The default reader of a request's body stream. */
export const readerOf = (body: NonNullable<Request["body"]>) => body.getReader();
export type BodyReader = ReturnType<typeof readerOf>;

/** What a read of the body answers when the deadline came first. */
export const EXPIRED = Symbol("the body deadline");

/** The deadline of one request's body: a promise that resolves to `EXPIRED` when its time is over, and the call that stops its timer. */
export interface Expiry {
  readonly promise: Promise<typeof EXPIRED>;
  clear(): void;
}

/** A deadline `ms` from now; one already over when `ms` is not positive. */
export const startExpiry = (ms: number): Expiry => {
  if (ms <= 0) return { promise: Promise.resolve(EXPIRED), clear: () => {} };
  const { promise, resolve } = Promise.withResolvers<typeof EXPIRED>();
  const timer = setTimeout(() => resolve(EXPIRED), ms);
  return { promise, clear: () => clearTimeout(timer) };
};

/** One read of a request body, or `EXPIRED` when its deadline passed first. */
export type Read = () => Promise<Awaited<ReturnType<BodyReader["read"]>> | typeof EXPIRED>;

/** Reads a stream until its first byte or its end: the first chunk that holds a byte, `undefined` for an empty stream. */
export const firstChunk = async (read: Read): Promise<Uint8Array | undefined | typeof EXPIRED> => {
  for (;;) {
    const result = await read();
    if (result === EXPIRED) return EXPIRED;
    if (result.done) return undefined;
    if (result.value.length > 0) return result.value;
  }
};

/** A request body read up to `max` bytes (4.4), from `first` on; `undefined` as soon as it holds more, without reading the rest. */
export const readBody = async (
  reader: BodyReader,
  read: Read,
  first: Uint8Array | undefined,
  max: number,
): Promise<Uint8Array | undefined | typeof EXPIRED> => {
  const chunks: Array<Uint8Array> = [];
  let length = 0;
  for (let chunk = first; ;) {
    if (chunk !== undefined) {
      length += chunk.length;
      if (length > max) {
        await reader.cancel();
        return undefined;
      }
      chunks.push(chunk);
    }
    const result = await read();
    if (result === EXPIRED) return EXPIRED;
    if (result.done) break;
    chunk = result.value;
  }
  const body = new Uint8Array(length);
  let offset = 0;
  for (const chunk of chunks) {
    body.set(chunk, offset);
    offset += chunk.length;
  }
  return body;
};
