/**
 * The names of collections and of the verbs of their operations (ATIP-0018 1.2 and 1.5 to 1.7): the closed table of listed
 * verbs, the words a tool declares in `tree.verbs` (ATIP-0022 3.1) and the plural names of collections. A tool that
 * declares contract `2.1` keeps to these words, so `defineTool` refuses one that breaks them; a tool of `2.0` is only
 * advised, by `atip check`, as every tool is of the shapes of `search` and of a transition. Root operations are not
 * judged.
 */
import type { CollectionSummary, TreeDocument } from "./catalog/documents.ts";
import { isWord, splitId } from "./operation.ts";

/**
 * What a listed verb is: one of the six standard verbs; a common verb that changes the state of one item and answers it
 * (a transition); or a common verb whose meaning alone is fixed.
 */
export type VerbKind = "standard" | "transition" | "common";

/** A verb of the closed table, with the words it replaces: no tool declares them. */
export type ListedVerb = {
  readonly verb: string;
  readonly kind: VerbKind;
  readonly replaces: ReadonlyArray<string>;
};

const listedAs =
  (kind: VerbKind) =>
  (verb: string, ...replaces: ReadonlyArray<string>): ListedVerb => ({ verb, kind, replaces });
const standard = listedAs("standard");
const transition = listedAs("transition");
const common = listedAs("common");

/** The standard verbs, then the common verbs, in the order of the tables of ATIP-0018 1.5 and 1.6. */
export const LISTED_VERBS: ReadonlyArray<ListedVerb> = [
  standard("list"),
  standard("get", "show"),
  standard("create"),
  standard("update"),
  standard("delete", "rm", "remove"),
  standard("search"),
  transition("cancel", "withdraw", "drop", "abandon", "dismiss"),
  transition("revoke", "yank", "unpublish", "overturn", "retract"),
  transition("restore", "unarchive", "undelete"),
  transition("undo", "revert"),
  transition("defer", "postpone", "hold", "snooze"),
  transition("complete", "done", "finish"),
  transition("approve", "ratify", "confirm"),
  transition("reject", "deny", "refuse", "decline", "dismiss"),
  transition("start", "wake", "boot", "launch"),
  transition("stop", "end", "halt", "kill", "terminate", "sleep", "disconnect"),
  transition("pause", "suspend"),
  transition("resume", "unpause", "unhold", "continue"),
  transition("enable", "activate"),
  transition("disable", "deactivate", "withhold"),
  transition("retry", "requeue", "rerun"),
  transition("answer", "reply"),
  transition("acknowledge", "ack"),
  transition("close", "resolve", "settle"),
  transition("release", "lift", "unlock"),
  transition("move", "transfer"),
  common("accept"),
  common("apply", "commit"),
  common("archive"),
  common("assign", "hand", "hand-over"),
  common("build", "compile"),
  common("check", "verify", "validate", "audit", "doctor"),
  common("claim", "take", "take-over", "fetch"),
  common("clear", "delete-all"),
  common("connect", "reconnect"),
  common("download", "listen", "watch"),
  common("erase", "forget", "expunge", "cut"),
  common("export"),
  common("import", "ingest"),
  common("install"),
  common("keep", "pin", "extend"),
  common("lock"),
  common("preview", "plan", "inspect", "dry"),
  common("promote"),
  common("prune", "purge", "compact", "gc"),
  common("publish"),
  common("reopen"),
  common("reset", "unpick", "wipe"),
  common("restart", "reboot"),
  common("retire", "decommission", "supersede"),
  common("rotate", "reissue", "renew"),
  common("sync", "refresh", "index"),
];

const listed = (word: string): ListedVerb | undefined =>
  LISTED_VERBS.find((entry) => entry.verb === word);

/** The listed verbs that replace `word`, as "`cancel` or `reject`". */
const replacements = (word: string): string | undefined => {
  const verbs = LISTED_VERBS.filter((entry) => entry.replaces.includes(word)).map(
    (entry) => `\`${entry.verb}\``,
  );
  return verbs.length === 0 ? undefined : verbs.join(" or ");
};

/** The standard verb a word begins with and puts a noun on (`list-changes`). */
const nounOnStandard = (word: string): string | undefined =>
  LISTED_VERBS.find((entry) => entry.kind === "standard" && word.startsWith(`${entry.verb}-`))
    ?.verb;

/**
 * Why `verb`, which is no listed verb, is not the verb of an operation of a collection (ATIP-0018 1.7). A replaced word
 * is named as that first (`delete-all` is `clear`), and a declared one is its declaration's problem alone.
 */
const verbProblem = (verb: string, declared: ReadonlySet<string>): string | undefined => {
  const instead = replacements(verb);
  if (instead !== undefined)
    return declared.has(verb) ? undefined : `\`${verb}\` is replaced: use ${instead}`;
  const noun = nounOnStandard(verb);
  if (noun !== undefined)
    return `\`${verb}\` puts a noun on the standard verb \`${noun}\`: make the noun a collection, or an argument of \`${noun}\``;
  const head = verb.includes("-") ? verb.slice(0, verb.indexOf("-")) : undefined;
  if ((head !== undefined && listed(head) !== undefined) || declared.has(verb)) return undefined;
  const ofHead = head === undefined ? undefined : replacements(head);
  if (ofHead !== undefined)
    return `\`${verb}\` begins with \`${String(head)}\`, which is replaced: use ${ofHead}`;
  return `\`${verb}\` is no listed verb: use one, \`<common verb>-<noun>\`, or declare it in tree.verbs with like, meaning and why`;
};

/** A collection that is no singleton has a plural name: one that ends in `s`, or one whose singular it declares. */
const collectionProblem = ({
  collection: name,
  singleton,
  singular,
}: CollectionSummary): string | undefined => {
  if (singular !== undefined) {
    if (singleton === true) return `the singleton ${name} takes no \`singular\``;
    if (name.endsWith("s")) return `collection ${name} ends in \`s\` and takes no \`singular\``;
    if (singular === name)
      return `collection ${name} is its own singular, a noun with no plural: name the item that is counted`;
    return isWord(singular)
      ? undefined
      : `collection ${name}: the singular \`${singular}\` is no word of ATIP-0018 1.1: lowercase kebab, at most 64 characters`;
  }
  return singleton === true || name.endsWith("s")
    ? undefined
    : `collection ${name} is not plural: use the plural, or declare \`singular\` when the plural is irregular; for a noun with no plural, name the item that is counted`;
};

/** The words `tree.verbs` declares, each judged (ATIP-0022 3.1). */
const declarations = (
  tree: TreeDocument,
): { readonly declared: ReadonlySet<string>; readonly problems: ReadonlyArray<string> } => {
  const declared = new Set<string>();
  const problems: Array<string> = [];
  for (const { verb, like, meaning, why } of tree.verbs ?? []) {
    if (!isWord(verb)) {
      problems.push(
        `\`${verb}\` is no word of ATIP-0018 1.1: lowercase kebab, at most 64 characters`,
      );
      continue;
    }
    if (declared.has(verb)) {
      problems.push(`\`${verb}\` is declared twice`);
      continue;
    }
    declared.add(verb);
    if (meaning.trim() === "") problems.push(`the \`meaning\` of \`${verb}\` is empty`);
    if (why.trim() === "") problems.push(`the \`why\` of \`${verb}\` is empty`);
    const instead = replacements(verb);
    const noun = nounOnStandard(verb);
    if (listed(verb) !== undefined)
      problems.push(`\`${verb}\` is a listed verb already: drop the declaration`);
    else if (instead !== undefined)
      problems.push(`\`${verb}\` is replaced: name the operation ${instead}`);
    else if (noun !== undefined)
      problems.push(
        `\`${verb}\` puts a noun on the standard verb \`${noun}\`, which no declaration allows`,
      );
    if (listed(like) === undefined)
      problems.push(`\`like\` of \`${verb}\` is \`${like}\`, which is no listed verb`);
  }
  return { declared, problems };
};

/** Every rule of words the tree breaks, one line each; empty when the names are right. */
export const nameProblems = (tree: TreeDocument): ReadonlyArray<string> => {
  const { declared, problems: declarationProblems } = declarations(tree);
  const problems = [
    ...(tree.collections ?? []).flatMap((summary) => collectionProblem(summary) ?? []),
    ...declarationProblems,
  ];
  const used = new Set<string>();
  for (const { operation: id } of tree.operations) {
    const { collection, verb } = splitId(id);
    if (collection === undefined) continue;
    used.add(verb);
    if (listed(verb) !== undefined) continue;
    const problem = verbProblem(verb, declared);
    if (problem !== undefined) problems.push(`${id}: ${problem}`);
  }
  for (const word of declared)
    if (!used.has(word))
      problems.push(
        `\`${word}\` is declared in tree.verbs and is the verb of no operation of a collection`,
      );
  return problems;
};
