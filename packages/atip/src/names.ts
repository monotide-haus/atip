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

/** Why the `singular` a collection declares is wrong (ATIP-0018 1.2). */
const singularProblem = ({
  collection: name,
  singleton,
  singular,
}: CollectionSummary): string | undefined => {
  if (singular === undefined) return undefined;
  if (singleton === true) return `the singleton ${name} takes no \`singular\``;
  if (name.endsWith("s")) return `collection ${name} ends in \`s\` and takes no \`singular\``;
  if (singular === name)
    return `collection ${name} is its own singular, a noun with no plural: name the item that is counted`;
  return isWord(singular)
    ? undefined
    : `collection ${name}: the singular \`${singular}\` is no word of ATIP-0018 1.1: lowercase kebab, at most 64 characters`;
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

/**
 * What is wrong with the words the tool declares, `singular` and `tree.verbs`, one line each. Whether the names of its
 * operations and collections are listed is judged by `atip check` (`L1.names`), not where the tool is defined: a tool
 * that moves its names over several releases still starts.
 */
export const declarationProblems = (tree: TreeDocument): ReadonlyArray<string> => {
  const { declared, problems } = declarations(tree);
  const used = new Set(
    tree.operations.flatMap(({ operation }) => {
      const { collection, verb } = splitId(operation);
      return collection === undefined ? [] : [verb];
    }),
  );
  return [
    ...(tree.collections ?? []).flatMap((summary) => singularProblem(summary) ?? []),
    ...problems,
    ...[...declared]
      .filter((word) => !used.has(word))
      .map(
        (word) =>
          `\`${word}\` is declared in tree.verbs and is the verb of no operation of a collection`,
      ),
  ];
};
