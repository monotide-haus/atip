/** stream-line.schema.json: one line of a stream output. */
import { Schema } from "effect";
import { extensible, json, text } from "./checks.ts";
import * as envelope from "./envelope.ts";
import * as step from "./step.ts";

/** Single-line event.id pattern (ATIP-0045 1.1): non-empty string with no CR, LF, or NUL. */
export const STREAM_EVENT_ID_PATTERN = /^[^\r\n\0]+$/;

/** Whether `id` is a valid ATIP-0045 1.1 stream `event.id`. */
export const isValidStreamEventId = (id: string): boolean =>
  id.length > 0 && STREAM_EVENT_ID_PATTERN.test(id);

const start = Schema.toType(
  extensible({
    type: Schema.Literal("start"),
    contract: envelope.defs.contract,
    contractVersion: envelope.defs.contractVersion,
    tool: envelope.defs.tool,
    toolVersion: envelope.defs.toolVersion,
    operation: step.defs.operationId,
    schemaVersion: envelope.defs.schemaVersion,
    output: Schema.optionalKey(envelope.defs.outputName).annotateKey({
      description:
        "The stream output that runs; required when the operation declares more than one output.",
    }),
  }),
);

const NUL_ESCAPE = "\\u0000";

const event = Schema.toType(
  extensible({
    type: Schema.Literal("event"),
    id: Schema.optionalKey(
      // the published pattern: the `u` flag and `\u0000` where the exported constant writes `\0`
      text().check(Schema.isPattern(new RegExp(`^[^\\r\\n${NUL_ESCAPE}]+$`, "u"))),
    ).annotateKey({
      description:
        "Optional single-line event identifier for resumable streams (ATIP-0045 1.1, ATIP-0045 1.4).",
    }),
    data: json,
  }),
);

const end = Schema.toType(Schema.Struct({ type: Schema.Literal("end"), result: envelope.root }));

export const root = Schema.toType(
  Schema.Union([start, event, end], { mode: "oneOf" }).annotate({
    title: "atip/2 stream line",
    description:
      "One line of a stream output (core: streams): a `start` line first, `event` lines, an `end` line last. An event's `data` follows the output's eventRef. The CLI prints a line as one NDJSON line and HTTP sends it as one server-sent event whose `event:` is the line's `type`; MCP has no frame and answers the `end` line's envelope. The order is a rule over the whole stream, checked by scripts/check.ts.",
  }),
);

export const defs = { start, event, end };
