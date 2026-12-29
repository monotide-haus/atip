# D77. The verbs of a collection are a closed list, and a tool declares a word of its own

Date: 2026-12-29 · Version: 2.1 (open) · Where: `spec/ATIP-0018-operations.md`, `spec/ATIP-0022-catalog.md`,
`spec/ATIP-0027-operation-design.md`, `schema/catalog.schema.json`

A caller that meets a new tool reads its verbs first. With five standard verbs and any other word as an action, one act
has a different word in each tool and in each collection, nouns stand where verbs do, and the caller reads every summary
to learn what a word means.

What it settles:

- **`search` is the sixth standard verb (ATIP-0018 1.5).** It declares `on: "collection"` as the action it was, so its
  route, its command line and a tool of `2.0` that has one do not change.
- **46 common verbs with one meaning each (ATIP-0018 1.6)**, and the words each replaces. Twenty are transitions of one
  item, which SHOULD have one shape.
- **The verb of a collection's operation is a standard verb, a common verb, `<common verb>-<noun>` or a declared word
  (ATIP-0018 1.7)**, never a standard verb with a noun. Root operations are not judged.
- **A tool declares a word the list lacks in `tree.verbs` (ATIP-0022 3.1)**, with the nearest listed verb, what it means
  and why a listed verb would lose something. A listed or replaced word cannot be declared, and a declared word is used.
- **A collection's name is plural (ATIP-0018 1.2).** It ends in `s`; an irregular plural declares its `singular`. A
  singleton is not judged.
- **The words bind a tool that declares `2.1`; a tool of `2.0` is advised.** `atip check` reports `L1.names` from the
  `schema` tree alone, so it is judged without a deep run.
- **The words bind now; the shapes of `search` and of a transition are advice, for both minors, until the tools have
  moved,** since another shape changes the arguments of an operation. `atip check` reports them as `L1.verb-shapes`.

Precedents:

- **PowerShell approved verbs:** a closed list with one meaning per verb and the synonyms not to use; an unapproved verb
  is warned.
- **Google AIP-136:** custom methods only where the standard methods do not fit, and never a standard verb in their name.
- **Kubernetes:** a small set of request verbs; another action is a subresource rather than a new verb.
- **ATIP's own error conditions (ATIP-0002 2.1):** the conditions are closed, and a tool names its own codes under them
  with a meaning.

Set aside:

- **No declared words, and a longer list.** Every domain word would enter the contract.
- **A dictionary of nouns in the checker.** A program without one judges the last letter, and the tool declares the rest.
- **A list of plurals apart from the collections.** It would be a second place and could name a collection that is gone.
