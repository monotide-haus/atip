# D76. The text of the root `--help` is at most 10,000 characters

Date: 2026-12-29 · Version: 2.1 (open) · Where: `spec/ATIP-0035-cli-help.md`

An agent reads the root `--help` first, and it pays for that text on every use. The SHOULD on listing groups and on
declaring them gave only an advisory, so a tool with many collections could print all of them and still conform.

What it settles:

- **A tool that declares `2.1` prints at most 10,000 characters (ATIP-0035 1.5).** The characters are Unicode code
  points, over the whole of stdout. It binds at L1. A tool that declares `2.0` SHOULD keep to it, since its minor is
  closed and takes no new MUST.
- **Groups are the way to get there.** A tool with many collections declares `groups` (ATIP-0022 3.1), shows them and
  leaves the operations to `<tool> <collection> --help` and `schema`.
- **The help of a subcommand has no limit, and neither has the number of collections.**

No outside standard gives a number. It was picked from measurements of the root `--help`, in characters: `gh` 2,007,
`kubectl` 3,273, `docker` 4,112, `helm` 8,381. A tool with 157 collections and no groups printed 15,968, and prints
2,695 once grouped.

Set aside:

- **A limit on the number of collections.** It would pass over a tool that declares groups and still prints everything.
