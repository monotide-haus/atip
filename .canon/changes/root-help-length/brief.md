---
touches: []
---

# The root help of a tool is at most 10,000 characters

Source: spec/ATIP-0035-cli-help.md#1---help-and---version

## Materials

- [ATIP-0035, section 1](spec/ATIP-0035-cli-help.md#1---help-and---version): what the root help prints.
- [D76](decisions/D76-root-help-length.md): why the limit exists and how the number was picked.

## Intent

An agent reads the root help of a tool first and pays for that text on every use. A tool with many collections can print
all of them there and still conform, because listing groups is only advised. Nothing measures the length.

## Desired outcome

==**The root help of a tool that declares contract 2.1 or later is at most 10,000 characters**==, and `atip check` says so. A
tool that declares 2.0 is told and still conforms.

## User flow

User names: `--help`, `L1.help-length`, `atip check`, `groups`, `schema`

- **F1:** The author of a 2.1 tool runs `atip check` against it → sees `L1.help-length` pass or fail → a longer root help
  ==**fails the level**==, with the measured length, the limit and what to do.
- **F2:** The author of a 2.0 tool runs the same check → sees an advisory for a longer root help → the level is still met.

## Step detail

### F1 Hold a 2.1 tool to the limit

==**The length is counted in Unicode code points**== over everything the root help writes to standard output. A failure names the
measured length and the limit, and says to declare `groups`, show them, and leave the operations of a collection to the
help of that collection. The number of collections and the help of a subcommand have no limit.

### F2 Advise a 2.0 tool

A tool that declares 2.0 has the same text judged, and a longer one is reported as a recommendation that was not
followed. It does not change whether the level is met.

## Acceptance

- **F1:** a root help of ==**exactly 10,000 characters passes**==, most of them longer than one byte. Failure path: one of 10,001
  characters fails the level and the report names 10001, 10000 and `groups`.
- **F2:** a 2.0 tool with a root help of 10,001 characters is reported and meets the level. Failure path: the same tool
  declaring 2.1 does not meet it.

## Questions and assumptions

- **Assumption:** 10,000 is the limit. No outside standard gives a number; it was picked from measurements of widely used
  command-line tools.
- **Assumption:** a 2.0 tool is advised and not failed, because its minor is closed and takes no new requirement.

## Out of scope

- A limit on the number of collections.
- A limit on the help of a subcommand.
- Changing what the Rust and TypeScript libraries print.
