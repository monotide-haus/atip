# How the generated schemas differ from the hand-written ones

Written by `bun run scripts/schema-parity.ts --write-differences`.

The generated files in this directory are to replace the hand-written ones. No document gets another verdict from them: `scripts/schema-parity.ts` and `crates/atip/tests/schema_parity.rs` check that. The `$id`, the `$schema`, the definition names, the titles and the descriptions are the same. What differs is how some things are spelled.

Apart from layout, these files are identical: `schema/batch-report.schema.json`, `schema/cli-input.schema.json`, `decisions/decisions.schema.json`, `docs/atip.cli.schema.json`.

## Layout

The generated files put every member on a line of its own, where the hand-written files often write a short object or list on one line, and some schema objects list their keywords in another order (`title`, `description`, `$ref`, `type`, `required` and `properties` come first).

What it means for a reader: the files are longer, and a line comparison of the two shows far more changes than there are.

Files: all fifteen. Example, `schema/warning-entry.schema.json`: the hand-written file has `"required": ["code", "meaning", "fix"]` on one line; the generated file gives each of the three names a line.

## The value of an extension pattern is written `{}` instead of `true`

Where a closed object also takes extension members (`patternProperties`), the hand-written file gives their value the schema `true`. The generated file writes the empty schema `{}`.

What it means for a reader: Nothing: `{}` and `true` both accept every value.

Files: `schema/catalog.schema.json`, `schema/envelope.schema.json`, `schema/error.schema.json`, `schema/guide.schema.json`, `schema/registry-entry.schema.json`, `schema/step.schema.json`, `schema/stream-line.schema.json`, `schema/warning-entry.schema.json`.

Example, `schema/catalog.schema.json` at `#/$defs/treeEntry/patternProperties/^x-[a-z][a-z0-9-]*$`: the hand-written file has `true`; the generated file has `{}`.

## A subschema states a type that its surroundings already require

A branch of a `oneOf`, a condition (`if`), a consequence (`then`) and the names of a map (`propertyNames`) now say `"type"`: `object`, `array` or `string`. The hand-written file leaves it out, because the enclosing schema already requires that type and a member name is always a string.

What it means for a reader: Each subschema is easier to read by itself. No document changes verdict.

Files: `schema/catalog.schema.json`, `schema/envelope.schema.json`, `spec/ATIP-0000.header.schema.json`, `spec/registries.schema.json`.

Example, `schema/catalog.schema.json` at `#/$defs/schemaMap/propertyNames`: the hand-written file has `{"pattern":"^[A-Za-z][A-Za-z0-9]*$"}`; the generated file has `{"type":"string","pattern":"^[A-Za-z][A-Za-z0-9]*$"}`.

## `not` is written inside `allOf`

A branch that forbids a member holds its `not` as the only entry of an `allOf`, and the schema inside the `not` says `"type": "object"` and lists the forbidden member.

What it means for a reader: One level more to read. The branch still says that the member must be absent.

Files: `schema/catalog.schema.json`.

Example, `schema/catalog.schema.json` at `#/$defs/queryField/allOf/0/oneOf/0`: the hand-written file has `{"not":{"required":["possibleValues"]}}`; the generated file has `{"allOf":[{"not":{"type":"object","required":["possibleValues"],"properties":{"possibleValues":{}}}}]}`.

## A required member is also listed under `properties`, with an empty schema

Where the hand-written file only names a member under `required`, the generated file also lists it under `properties` as `{}`.

What it means for a reader: Nothing: `{}` accepts every value, and the member's real shape is still stated where it was.

Files: `schema/catalog.schema.json`, `spec/ATIP-0000.header.schema.json`.

Example, `schema/catalog.schema.json` at `#/$defs/queryField/allOf/0/oneOf/1/properties/possibleValues`: the hand-written file has nothing; the generated file has `{}`.

## `type` is not written beside `const`

A member fixed to one value is written with `const` alone.

What it means for a reader: Nothing: the value of `const` fixes the type too.

Files: `spec/status.schema.json`.

Example, `spec/status.schema.json` at `#/properties/schemaVersion`: the hand-written file has `{"type":"integer","const":3}`; the generated file has `{"const":3}`.
