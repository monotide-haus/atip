# D47. zod instead of ajv in the TypeScript code

Date: 2026-11-30 · Version: 1.6.2 · Where: none yet (direction only)

> 그리고 ajv 말고 zod 최신 쓰라고해.

The TypeScript code uses the latest zod (4.6.x) in place of ajv. This is a direction only: the implementation is pending and no code changes with 1.6.2. The JSON Schemas in `schema/` stay the normative shapes (spec 1.4).

The owner confirmed this on 2026-12-01. Asked how far zod goes, the owner chose zod for every schema on the TypeScript side. The
wire shapes (envelope, error, registry rows, `schema` documents) are written in zod, and `@journeykit/atip/validate`
and `scripts/check.ts` validate with them. `defineCommand` takes a zod object as its input in place of an Effect Schema
`Struct`. `schema/*.json` stays the normative shape for Rust and other languages, and a test holds the zod shapes and
the JSON Schemas to the same verdict on every example.
