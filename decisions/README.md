# Decisions

A decision record keeps one decision the owner took about ATIP, in the words it was taken, with the date, the version
of the spec it went into and the spec sections it touched. The spec and its annexes carry none of this: they say what a
tool and a caller must do, and a record here says why. Ids never change. A reason to change a decision goes through
`spec/core.md` 13: a change that breaks a conforming tool or caller is `atip/2`. The text of [D1](decisions.gen.md#decisions-D1)
to [D44](decisions.gen.md#decisions-D44) is kept as taken, so a section number inside one is that of the release that
took it; the `atip/1` spec is at the tag `v1.6.2`, and the guide that mapped the 1.2 sections to the 1.3 ones went with
it. Non-normative documents cite a record as `decisions/D<n>` ([D48](decisions.gen.md#decisions-D48)).

The canonical index of decision records lives in [decisions.json](decisions.json), in the shape of
[decisions.schema.json](decisions.schema.json), which `bun run scripts/schemas.ts --check` holds it to
([D68](decisions.gen.md#decisions-D68)), and the generated table of all records is in [decisions.gen.md](decisions.gen.md).
