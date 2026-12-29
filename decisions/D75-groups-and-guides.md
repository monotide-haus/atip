# D75. A tool groups its collections and a collection names its guides

Date: 2026-12-29 · Version: 2.1 (open) · Where: `spec/ATIP-0022-catalog.md`, `spec/ATIP-0035-cli-help.md`, `schema/catalog.schema.json`

A tool with many collections gives its caller one flat list. The caller reads every summary to find where to look, and
nothing tells it which guide to read before it uses a collection.

What it settles:

- **`tree.groups` groups collections.** Each group has a name, a summary and the names of its collections, in the
  declared order. A collection is in at most one group and may be in none. A binding that does not serve a collection
  drops it from its group, and drops a group left empty.
- **A collection document carries `guides`.** Each is an id that `skills.list` lists. The tree does not repeat them: a
  caller reads them when it opens the collection.
- **`search` counts the summary of the operation's collection.** A task that names what a collection is about finds its
  operations, though none of their summaries says it.
- **The first answer of a tool with groups is short on every binding.** `schema` without arguments then leaves out the
  entries of the operations of collections, as it already may on MCP, and `meta.next` names the step to a collection. A
  tool of 581 operations answered 125,000 characters to the command that the first line of its `--help` names. It is a
  minor change, unlike the same one on MCP: only a tree that carries `groups` is short, no released tool declared them, and a
  tree without them is whole as before. A caller that does not know `groups` still finds every collection, takes one
  without an entry from its collection document, and has the step to it in `meta.next`.
- **All of it is optional, and a tool that declares groups or guides declares `2.1`.**

Set aside:

- **A priority, or a short text for prompts, on an operation or a collection.** What a caller puts in its prompt is the
  caller's choice, and a tool serves many callers.
- **Rules that are always on.** A guide is read when it is needed.
- **Preconditions between operations.** A server that knows a condition refuses and names the step in `error.hint`
  (ATIP-0021 2.1). A precondition in the catalog would be a second place for the same rule, and it could not see the state
  the server sees.
