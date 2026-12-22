/** guide.schema.json: the `data` of the guide operation `skills.get`. */
import { Schema } from "effect";
import { extensible, text } from "./checks.ts";

export const root = Schema.toType(
  extensible({
    id: Schema.String.check(
      Schema.isMaxCodePoints(64),
      Schema.isPattern(/^[a-z][a-z0-9]*(-[a-z0-9]+)*$/u),
    ).annotateKey({ description: "The guide's name." }),
    description: text().check(Schema.isMaxCodePoints(1024)).annotateKey({
      description: "What the guide covers and when to read it.",
    }),
    text: text().annotateKey({ description: "The guide as Markdown." }),
    full: Schema.optionalKey(Schema.Boolean).annotateKey({
      description: "Whether the `full` material is included.",
    }),
  }).annotate({
    title: "atip/2 `skills.get` data",
    description:
      "The `data` of the guide operation `skills.get` (core: the guide), on every binding. `skills.list` answers `{items: [{id, description}]}` with `meta.page`.",
  }),
);

export const defs = {};
