//! The operations of a clap command (ATIP-0018 1, ATIP-0033 1): a top-level subcommand is a root operation, or a
//! collection whose subcommands are its verbs; the id is `verb` or `collection.verb`.

use clap::Command;

use crate::id;

use super::Problem;

/// The subcommands of `cmd` a caller can run: everything but clap's own `help`, sorted by name.
pub fn subcommands(cmd: &Command) -> Vec<&Command> {
    let mut subs: Vec<&Command> = cmd
        .get_subcommands()
        .filter(|sub| sub.get_name() != "help")
        .collect();
    subs.sort_by(|a, b| a.get_name().cmp(b.get_name()));
    subs
}

/// One operation of the tree.
#[derive(Debug, Clone)]
pub struct Node<'a> {
    /// The operation id.
    pub id: String,
    pub cmd: &'a Command,
}

/// The tree of a clap command: its collections (the top-level subcommands that have subcommands, by name) and its
/// operations, sorted by id.
#[derive(Debug, Clone)]
pub struct Tree<'a> {
    pub collections: Vec<(String, &'a Command)>,
    pub operations: Vec<Node<'a>>,
}

fn unsupported(operation: &str, shape: String) -> Problem {
    Problem::Unsupported {
        operation: operation.to_string(),
        argument: None,
        shape,
    }
}

/// What the catalog cannot say of one command of the tree: a word outside the grammar, an alias (nothing is auto-corrected
/// or kept under another name, ATIP-0024 2.1, ATIP-0004 4), a hidden command (the catalog would not list what the parser
/// runs), external subcommands.
fn check(cmd: &Command, id: &str) -> Result<(), Problem> {
    let word = cmd.get_name();
    if !id::is_word(word) {
        return Err(unsupported(
            id,
            format!(
                "the command word `{word}` is not a word of an operation id (lower-case letters, digits, single `-` inside)"
            ),
        ));
    }
    if cmd.get_all_aliases().next().is_some()
        || cmd.get_short_flag().is_some()
        || cmd.get_long_flag().is_some()
    {
        return Err(unsupported(
            id,
            "the command has an alias or is a flag subcommand: a command is run by its one name"
                .to_string(),
        ));
    }
    if cmd.is_hide_set() {
        return Err(unsupported(
            id,
            "the command is hidden: the catalog lists every command the parser runs".to_string(),
        ));
    }
    if cmd.is_allow_external_subcommands_set() {
        return Err(unsupported(
            id,
            "the command allows external subcommands: an unknown word is refused with OPERATION_NOT_FOUND".to_string(),
        ));
    }
    Ok(())
}

/// The collections and operations of `root`, the operations sorted by id. `root` must be built (`Command::build`) so that
/// a parent's global arguments have reached its children.
///
/// # Errors
/// A [`Problem`] for a command the catalog cannot say, an id over 64 characters, or a verb with subcommands of its own:
/// an id has at most two words (ATIP-0018 1.1).
pub fn nodes(root: &Command) -> Result<Tree<'_>, Problem> {
    if root.is_allow_external_subcommands_set() {
        return Err(unsupported(
            "",
            "the root command allows external subcommands: an unknown word is refused with OPERATION_NOT_FOUND".to_string(),
        ));
    }
    let mut collections = Vec::new();
    let mut operations = Vec::new();
    for sub in subcommands(root) {
        let name = sub.get_name().to_string();
        check(sub, &name)?;
        let verbs = subcommands(sub);
        if verbs.is_empty() {
            operations.push(Node { id: name, cmd: sub });
            continue;
        }
        collections.push((name.clone(), sub));
        for verb in verbs {
            let id = id::join(Some(&name), verb.get_name());
            check(verb, &id)?;
            if !id::is_operation_id(&id) {
                return Err(unsupported(
                    &id,
                    format!(
                        "the operation id is longer than {} characters",
                        id::MAX_OPERATION_ID
                    ),
                ));
            }
            if !subcommands(verb).is_empty() {
                return Err(unsupported(
                    &id,
                    "a verb has no subcommands: an operation id is `[collection.]verb` (ATIP-0018 1.1)".to_string(),
                ));
            }
            operations.push(Node { id, cmd: verb });
        }
    }
    operations.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(Tree {
        collections,
        operations,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree() -> Command {
        let mut root = Command::new("tool")
            .subcommand(Command::new("zed").about("z"))
            .subcommand(
                Command::new("findings")
                    .about("f")
                    .subcommand(Command::new("list").about("l"))
                    .subcommand(Command::new("close").about("c")),
            )
            .subcommand(Command::new("alpha").about("a"));
        root.build();
        root
    }

    #[test]
    fn a_top_level_command_is_a_root_operation_or_a_collection_of_verbs() {
        let root = tree();
        let tree = nodes(&root).expect("a tree");
        let ids: Vec<&str> = tree
            .operations
            .iter()
            .map(|node| node.id.as_str())
            .collect();
        assert_eq!(ids, ["alpha", "findings.close", "findings.list", "zed"]);
        let collections: Vec<&str> = tree
            .collections
            .iter()
            .map(|(name, _)| name.as_str())
            .collect();
        assert_eq!(collections, ["findings"]);
    }

    #[test]
    fn an_alias_a_hidden_command_a_word_outside_the_grammar_and_a_third_word_are_refused() {
        for (cmd, shape) in [
            (Command::new("run").about("r").alias("go"), "alias"),
            (Command::new("run").about("r").hide(true), "hidden"),
            (Command::new("Run").about("r"), "not a word"),
            (Command::new("run_it").about("r"), "not a word"),
            (
                Command::new("runs").about("r").subcommand(
                    Command::new("get")
                        .about("g")
                        .subcommand(Command::new("now").about("n")),
                ),
                "no subcommands",
            ),
        ] {
            let mut root = Command::new("tool").subcommand(cmd);
            root.build();
            let problem = nodes(&root).expect_err("refused");
            assert!(problem.to_string().contains(shape), "{problem}");
        }
    }
}
