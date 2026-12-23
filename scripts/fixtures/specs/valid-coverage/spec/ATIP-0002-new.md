---
id: "ATIP-0002"
title: "New thing"
status: "candidate"
requirement: "optional"
binds: ["tool","caller"]
wire: "atip/2"
depends: ["ATIP-0000@1.1","EFX-0003@1.0"]
replaces: ["ATIP-0001"]
registers: ["fx-names"]
conformance: "conformance/fx.md"
implemented-in: ["impl/names.ts","journeyWorker/other@abcdef0"]
x-level: "L1"
revisions:
  - {"rev":"1.0","date":"2026-01-02","class":"major","summary":"first draft","author":"a-1","reviewer":"r-1","status":"draft","pins":[{"spec":"EFX-0003@1.0","commit":"abcdef0"}]}
  - {"rev":"1.1","date":"2026-01-02","class":"minor","summary":"candidate","author":"a-1","reviewer":"r-1","status":"candidate","migration":"none"}
---

# ATIP-0002: New thing

The key words MUST, MUST NOT, SHOULD and MAY are to be read as in BCP 14 (RFC 2119, RFC 8174) when in capitals.

## 1. Names

1.1. **Form.** A name MUST be lower
case. A caller reads `MUST` as a word of a name, e.g. `fx.MUST`. A name MUST NOT end in a digit, cf. ATIP-0001 1.1.

1. **Reuse.** A tool MUST NOT reuse a name.
2. A name is short.

| Member | Rule |
| --- | --- |
| `name` | Text. MUST be present. |

```text
A line of fenced code MUST not count.
```
