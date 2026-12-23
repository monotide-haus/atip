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

## 1. Names

1.1. A name MUST be lower case, as `x MUST` is not, and MUST be short.
