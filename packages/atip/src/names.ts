/**
 * The names of collections and of the verbs of their operations (ATIP-0018 1.2 and 1.5 to 1.7): the closed table of listed
 * verbs, the words a tool declares in `tree.verbs` (ATIP-0022 3.1), the plural names of collections and the shapes a
 * listed verb fixes. A tool that declares contract `2.1` keeps to these rules, so `defineTool` refuses one that breaks
 * them; a tool of `2.0` is only advised, by `atip check`. Root operations are not judged.
 */
import type { CollectionSummary, TreeDocument } from "./catalog/documents.ts";
import { isJsonObject, type JsonObject } from "./json.ts";
import { splitId } from "./operation.ts";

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

/** Why `verb`, which is no listed verb, is not the verb of an operation of a collection (ATIP-0018 1.7). */
const verbProblem = (verb: string, declared: ReadonlySet<string>): string | undefined => {
  const noun = nounOnStandard(verb);
  if (noun !== undefined)
    return `\`${verb}\` puts a noun on the standard verb \`${noun}\`: make the noun a collection, or an argument of \`${noun}\``;
  const head = verb.includes("-") ? verb.slice(0, verb.indexOf("-")) : undefined;
  if ((head !== undefined && listed(head) !== undefined) || declared.has(verb)) return undefined;
  const instead = replacements(verb);
  if (instead !== undefined) return `\`${verb}\` is replaced: use ${instead}`;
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
    return singular === name
      ? `collection ${name} is its own singular, a noun with no plural: name the item that is counted`
      : undefined;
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
  for (const { verb, like } of tree.verbs ?? []) {
    if (declared.has(verb)) {
      problems.push(`\`${verb}\` is declared twice`);
      continue;
    }
    declared.add(verb);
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

/** What the rules read of an operation beyond its tree entry. */
export type NamedOperation = {
  readonly document: {
    readonly outputs: ReadonlyArray<{ readonly schemaRef: string; readonly batch?: boolean }>;
  };
  readonly schemas: { readonly schemas: { readonly [name: string]: unknown } };
  readonly arguments: ReadonlyArray<{ readonly name: string }>;
};

const REF = "#/schemas/";

/** Whether the schema `ref` names is an object requiring `items`, an array of `item`: what `list` and `search` answer. */
const answersItems = (schemas: NamedOperation["schemas"]["schemas"], ref: string, item: string) => {
  let root = schemas[ref.slice(REF.length)];
  const seen = new Set<unknown>();
  while (isJsonObject(root) && typeof root["$ref"] === "string" && !seen.has(root)) {
    seen.add(root);
    root = schemas[root["$ref"].slice(REF.length)];
  }
  if (!isJsonObject(root)) return false;
  const { required, properties } = root as JsonObject;
  const items = isJsonObject(properties) ? properties["items"] : undefined;
  return (
    Array.isArray(required) &&
    required.includes("items") &&
    isJsonObject(items) &&
    items["type"] === "array" &&
    isJsonObject(items["items"]) &&
    items["items"]["$ref"] === item
  );
};

/** Every rule of names the catalog breaks, one line each; empty when the names are right. */
export const nameProblems = (
  tree: TreeDocument,
  operations: ReadonlyMap<string, NamedOperation>,
): ReadonlyArray<string> => {
  const summaries = new Map(
    (tree.collections ?? []).map((summary) => [summary.collection, summary]),
  );
  const { declared, problems: declarationProblems } = declarations(tree);
  const problems = [
    ...[...summaries.values()].flatMap((summary) => collectionProblem(summary) ?? []),
    ...declarationProblems,
  ];
  const used = new Set<string>();
  for (const { operation: id, effect, on } of tree.operations) {
    const { collection, verb } = splitId(id);
    if (collection === undefined) continue;
    used.add(verb);
    const summary = summaries.get(collection);
    const singleton = summary?.singleton === true;
    const item = summary?.item;
    const operation = operations.get(id);
    const known = listed(verb);
    if (known === undefined) {
      const problem = verbProblem(verb, declared);
      if (problem !== undefined) problems.push(`${id}: ${problem}`);
    } else if (known.kind === "transition") {
      // a transition acts on one item (of a singleton, on the collection), changes state and answers the item; a
      // destructive one answers its preview and commit reports (ATIP-0041 1)
      const scope = singleton ? "collection" : "item";
      if (on !== scope) problems.push(`${id}: a transition acts on the ${scope}`);
      if (effect === "read") problems.push(`${id}: a transition is a write or destructive`);
      if (
        effect === "write" &&
        item !== undefined &&
        operation?.document.outputs.some(
          (output) => output.batch !== true && output.schemaRef === item,
        ) === false
      )
        problems.push(`${id}: a transition answers the item ${item}`);
    } else if (verb === "search") {
      if (on !== "collection" || effect !== "read" || singleton)
        problems.push(
          `${id}: search is a read on the collection, of a collection that is no singleton`,
        );
      if (operation === undefined) continue;
      const missing = ["query", "limit", "cursor"].filter(
        (name) => !operation.arguments.some((argument) => argument.name === name),
      );
      if (missing.length > 0)
        problems.push(
          `${id}: search takes query, limit and cursor, and lacks ${missing.join(", ")}`,
        );
      if (
        item !== undefined &&
        !operation.document.outputs.some(
          (output) =>
            output.batch !== true &&
            answersItems(operation.schemas.schemas, output.schemaRef, item),
        )
      )
        problems.push(`${id}: search answers an object requiring items, an array of ${item}`);
    }
  }
  for (const word of declared)
    if (!used.has(word))
      problems.push(
        `\`${word}\` is declared in tree.verbs and is the verb of no operation of a collection`,
      );
  return problems;
};
