/**
 * `schema` with `search` (ATIP-0026), and the tree entry it and the tree list an operation by.
 */
import type { Catalog } from "../catalog.ts";
import type { OperationDocument, TreeEntry } from "./documents.ts";

/** An operation as the tree lists it. */
export const treeEntry = (document: OperationDocument): TreeEntry => ({
  operation: document.operation,
  summary: document.summary,
  effect: document.effect,
  ...(document.on === undefined ? {} : { on: document.on }),
});

/** The words of `text`: runs of letters and digits of any script. A combining mark belongs to its letter. */
const wordsOf = (text: string): ReadonlyArray<string> =>
  text
    .normalize("NFC")
    .toLowerCase()
    .split(/[^\p{L}\p{M}\p{N}]+/u);

/** The letters a word needs to be told from a particle: three in ASCII, two in another script (`메일`, `会議`). */
const lettersNeeded = (word: string) => (/^[a-z0-9]*$/.test(word) ? 3 : 2);

/**
 * `schema` with `search` (ATIP-0026 1.1): the operations whose words best cover the task's. Each word of the task counts
 * once for the summary and once for the id; the answer is the group with the best score, in declared order, so that it
 * stays shorter than the tree. No match is an empty answer.
 */
export const search = (catalog: Catalog, query: string): ReadonlyArray<TreeEntry> => {
  const words = [...new Set(wordsOf(query).filter((word) => word.length >= lettersNeeded(word)))];
  const matches = (text: string) => {
    const vocabulary = wordsOf(text);
    return words.filter((word) =>
      vocabulary.some(
        (term) =>
          term.startsWith(word) ||
          // A task's `notes` holds `note`, and `메일에서` holds `메일`.
          (word.startsWith(term) && term.length > (lettersNeeded(term) === 3 ? 3 : 1)),
      ),
    ).length;
  };
  const scored = [...catalog.operations.values()].map((operation) => ({
    operation,
    score: matches(operation.document.summary) + matches(operation.document.operation),
  }));
  const best = Math.max(0, ...scored.map((entry) => entry.score));
  return best === 0
    ? []
    : scored
        .filter((entry) => entry.score === best)
        .map((entry) => treeEntry(entry.operation.document));
};
