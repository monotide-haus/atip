/**
 * JSON text read with `Schema`, for the modules that load `effect`.
 */
import { Option, Schema } from "effect";
import { isJson, type Json } from "./json.ts";

const decode = Schema.decodeUnknownOption(Schema.fromJsonString(Schema.Unknown));

/** The value of a JSON text, as `JSON.parse` reads it; `None` for a text that is none. */
export const jsonText = (text: string): Option.Option<Json> => Option.filter(decode(text), isJson);
