/**
 * JSON text read with `Schema`, for the modules that load `effect`.
 */
import { type Option, Schema } from "effect";
import type { Json } from "./json.ts";

const decode = Schema.decodeUnknownOption(Schema.fromJsonString(Schema.Unknown));

/** The value of a JSON text, as `JSON.parse` reads it; `None` for a text that is none. */
export const jsonText = (text: string): Option.Option<Json> =>
  // unchecked-cast: what a JSON text reads to is a JSON value, of which the schema of `unknown` says no more
  decode(text) as Option.Option<Json>;
