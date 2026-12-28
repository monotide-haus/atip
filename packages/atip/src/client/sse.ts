/**
 * The Server-Sent Events of a stream's reply (ATIP-0050 1.1, framed as WHATWG HTML 9.2 frames them). Only the `data`
 * of a frame is read: it holds the whole stream item, so `event:` and `id:` say nothing more.
 */

/** A reply of `fetch`, as much of it as the client reads. */
export interface Reply {
  readonly status: number;
  text(): Promise<string>;
  readonly body?: {
    getReader(): {
      read(): Promise<{ readonly done: boolean; readonly value?: Uint8Array | undefined }>;
      cancel(): Promise<unknown>;
    };
  } | null;
  /** Only a reply of Lynx's `fetch` has it, and in it a `streamingId` only where the body arrives as a stream. */
  readonly lynxExtension?: { readonly streamingId?: unknown };
}

/**
 * The `data` of each frame of `reply`, as its bytes arrive; the whole text at once where there is no `TextDecoder` or
 * no readable body. Leaving the loop cancels the body. A frame without its blank line is never given.
 *
 * Reading `body` of a Lynx reply that does not stream gives null and counts as having read it: `text()` then answers
 * undefined. So `body` of such a reply is not touched.
 */
export const frames = async function* (reply: Reply): AsyncGenerator<string, void, void> {
  const lynx = reply.lynxExtension;
  const whole =
    typeof TextDecoder === "undefined" || (lynx !== undefined && lynx.streamingId === undefined);
  const reader = whole ? undefined : reply.body?.getReader?.();
  const streamed = reader && { reader, decoder: new TextDecoder() };
  let held = "";
  // whether the text so far ends in a CR, whose LF may open the next chunk
  let cr = false;
  try {
    for (let open = true; open;) {
      let chunk = "";
      if (streamed === undefined) {
        chunk = await reply.text();
        open = false;
      } else {
        const part = await streamed.reader.read();
        if (part.done) open = false;
        else chunk = streamed.decoder.decode(part.value, { stream: true });
      }
      if (chunk === "") continue;
      if (cr && chunk[0] === "\n") chunk = chunk.slice(1);
      cr = chunk.endsWith("\r");
      held += chunk.replace(/\r\n?/g, "\n");
      for (let at; (at = held.indexOf("\n\n")) >= 0;) {
        const data = held
          .slice(0, at)
          .split("\n")
          .filter((line) => line === "data" || line.startsWith("data:"))
          .map((line) => line.slice(5).replace(/^ /, ""));
        held = held.slice(at + 2);
        if (data.length > 0) yield data.join("\n");
      }
    }
  } finally {
    // failure-policy: a body that will not cancel is left to the runtime: the frames wanted were read
    reader?.cancel().catch(() => {});
  }
};
