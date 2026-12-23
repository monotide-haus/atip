//! One clap argument as an argument object (ATIP-0019 5.1, ATIP-0033 3 and 5.2).
//!
//! The name is [`id::clap_argument_name`], the one rule the runtime reads argv with. Everything else is read from clap's
//! getters: the action (`SetTrue` is a `boolean`, `Count` an `integer` with `cli.count`), the possible values (`enum`), the
//! value parser's output type (`integer`, `number`, `path`, text), the defaults parsed with the argument's type, the
//! delimiter (`cli.commaList`), the placeholder, the environment variable. What clap cannot say (a parser of the tool's own,
//! a domain, `required_unless_present`) comes from the table's [`ArgRow`], and an argument the catalog cannot express is a
//! [`Problem`], never a guess.

use std::any::TypeId;
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::PathBuf;

use clap::builder::ValueParser;
use clap::{Arg, ArgAction};
use serde_json::{Value, json};

use crate::catalog::{SAFE_INTEGER, reserved_argument};
use crate::doc::{Argument, Cli, ValueType};
use crate::id;

use super::{ArgRow, Problem};

/// What the table says of an argument: the tool-wide row and the operation's own, which wins member by member.
#[derive(Debug, Clone, Copy, Default)]
pub struct Rows<'a> {
    pub tool: Option<&'a ArgRow>,
    pub op: Option<&'a ArgRow>,
}

impl<'a> Rows<'a> {
    fn value_type(self) -> Option<ValueType> {
        self.op
            .and_then(|row| row.value_type)
            .or_else(|| self.tool.and_then(|row| row.value_type))
    }

    fn domain(self) -> Option<&'a Value> {
        self.op
            .and_then(|row| row.domain.as_ref())
            .or_else(|| self.tool.and_then(|row| row.domain.as_ref()))
    }

    fn default_note(self) -> Option<&'a String> {
        self.op
            .and_then(|row| row.default_note.as_ref())
            .or_else(|| self.tool.and_then(|row| row.default_note.as_ref()))
    }

    fn required(self) -> Option<bool> {
        self.op
            .and_then(|row| row.required)
            .or_else(|| self.tool.and_then(|row| row.required))
    }

    fn extensions(self) -> BTreeMap<String, Value> {
        let mut merged = BTreeMap::new();
        for row in [self.tool, self.op].into_iter().flatten() {
            merged.extend(
                row.extensions
                    .iter()
                    .map(|(name, value)| (name.clone(), value.clone())),
            );
        }
        merged
    }
}

/// One argument projected.
#[derive(Debug, Clone, PartialEq)]
pub struct Projected {
    pub argument: Argument,
    /// clap has no help for it. An argument object needs one; a reserved argument named by its name does not.
    pub help_missing: bool,
}

/// Whether `arg` is no argument of an operation: clap's own `--help` and `--version`, and the transport flags `--json` and
/// `--input` (ATIP-0033 4), which every operation accepts and no catalog lists.
pub fn is_transport(arg: &Arg) -> bool {
    matches!(
        arg.get_action(),
        ArgAction::Help | ArgAction::HelpShort | ArgAction::HelpLong | ArgAction::Version
    ) || (!arg.is_positional() && matches!(arg.get_long(), Some("json" | "input")))
}

/// The name of `arg` in the catalog.
pub fn name_of(arg: &Arg) -> String {
    id::clap_argument_name(arg)
}

/// How `arg` reads in the catalog's words, for a message: `--long` or the id of an operand.
fn shown(arg: &Arg) -> String {
    arg.get_long()
        .map_or_else(|| arg.get_id().to_string(), |long| format!("--{long}"))
}

/// What the value parser says of the type.
enum Read {
    Known(ValueType),
    /// clap's built-in text parser: a `string`, or what the table says it carries (`json`, `path`).
    Text,
    /// A parser of the tool's own.
    Unknown,
}

fn integer_width(parser: &ValueParser) -> Option<(u32, bool)> {
    let id = parser.type_id();
    macro_rules! widths {
        ($($int:ty => $bits:expr, $signed:expr;)*) => {
            $(if id == TypeId::of::<$int>() { return Some(($bits, $signed)); })*
        };
    }
    widths! {
        i8 => 8, true; i16 => 16, true; i32 => 32, true; i64 => 64, true; isize => 64, true;
        u8 => 8, false; u16 => 16, false; u32 => 32, false; u64 => 64, false; usize => 64, false;
    }
    None
}

/// The bounds the Rust integer type of the argument carries, within ±(2^53-1): an unsigned type refuses a negative
/// value, a narrow one its overflow (ATIP-0019 2). `None` for a type the safe range bounds already (`i64`).
fn implicit_bounds(arg: &Arg) -> Option<Value> {
    let (bits, signed) = integer_width(arg.get_value_parser())?;
    let (minimum, maximum): (i128, i128) = if signed {
        (-(1i128 << (bits - 1)), (1i128 << (bits - 1)) - 1)
    } else {
        (0, (1i128 << bits) - 1)
    };
    let safe = i128::from(SAFE_INTEGER);
    let mut domain = serde_json::Map::new();
    if minimum > -safe {
        domain.insert("minimum".into(), json!(minimum));
    }
    if maximum < safe {
        domain.insert("maximum".into(), json!(maximum));
    }
    (!domain.is_empty()).then_some(Value::Object(domain))
}

fn read_parser(arg: &Arg) -> Result<Read, String> {
    let parser = arg.get_value_parser();
    let id = parser.type_id();
    if integer_width(parser).is_some() {
        return Ok(Read::Known(ValueType::Integer));
    }
    if id == TypeId::of::<f64>() || id == TypeId::of::<f32>() {
        return Ok(Read::Known(ValueType::Number));
    }
    // A built-in parser is told from a parser of the tool's own that returns the same type only by its name.
    let builtin = id == TypeId::of::<String>()
        || id == TypeId::of::<OsString>()
        || id == TypeId::of::<PathBuf>()
        || id == TypeId::of::<bool>();
    if builtin {
        match format!("{parser:?}").as_str() {
            "ValueParser::string" | "ValueParser::os_string" => return Ok(Read::Text),
            "ValueParser::path_buf" => return Ok(Read::Known(ValueType::Path)),
            "ValueParser::bool" => {
                return Err("its value parser takes the word `true` or `false`; a boolean argument is a flag (`ArgAction::SetTrue`)".to_string())
            }
            _ => {}
        }
    }
    Ok(Read::Unknown)
}

/// The possible values of `arg`, as an `enum` lists them; one the parser accepts and the catalog cannot list is refused.
fn possible_values(arg: &Arg) -> Result<Vec<String>, String> {
    let mut members = Vec::new();
    for value in arg.get_possible_values() {
        if value.is_hide_set() {
            return Err(format!(
                "the possible value `{}` is hidden: the catalog lists every value the parser accepts",
                value.get_name()
            ));
        }
        if value.get_name_and_aliases().nth(1).is_some() {
            return Err(format!(
                "the possible value `{}` has an alias: a value is one spelling",
                value.get_name()
            ));
        }
        members.push(value.get_name().to_string());
    }
    if !members.is_empty() && arg.is_ignore_case_set() {
        return Err(
            "the possible values are matched ignoring case: an enum value is one exact spelling"
                .to_string(),
        );
    }
    Ok(members)
}

/// `forAgent` as the `--help` placeholder it has by default, `FOR_AGENT` (ATIP-0033 3.1).
fn upper_snake(name: &str) -> String {
    let mut out = String::with_capacity(name.len() + 4);
    for c in name.chars() {
        if c.is_ascii_uppercase() {
            out.push('_');
        }
        out.push(c.to_ascii_uppercase());
    }
    out
}

/// `^[A-Z0-9_|:=@.-]*[A-Z][A-Z0-9_|:=@.-]*$` (ATIP-0033 3.1).
fn is_value_name(name: &str) -> bool {
    name.chars()
        .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || "_|:=@.-".contains(c))
        && name.chars().any(|c| c.is_ascii_uppercase())
}

/// `^[A-Z][A-Z0-9_]*$` (ATIP-0033 3.1).
fn is_env_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_uppercase())
        && chars.all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
}

/// Adds `part` to the domain: the tighter of each bound, the one `pattern` or other keyword either has; two different
/// values of anything else have no combination and are an error.
fn merge(domain: &mut Option<Value>, part: Value) -> Result<(), String> {
    let Some(held) = domain else {
        *domain = Some(part);
        return Ok(());
    };
    let (Some(held), Some(part)) = (held.as_object_mut(), part.as_object()) else {
        return Err("a domain is a JSON object".to_string());
    };
    for (keyword, value) in part {
        match held.get(keyword).cloned() {
            None => {
                held.insert(keyword.clone(), value.clone());
            }
            Some(existing) if existing == *value => {}
            Some(existing) => {
                let (Some(old), Some(new)) = (existing.as_f64(), value.as_f64()) else {
                    return Err(format!(
                        "the domains give `{keyword}` two values: {existing} and {value}"
                    ));
                };
                let take_new = match keyword.as_str() {
                    "minimum" | "exclusiveMinimum" | "minLength" => new > old,
                    "maximum" | "exclusiveMaximum" | "maxLength" => new < old,
                    _ => {
                        return Err(format!(
                            "the domains give `{keyword}` two values: {existing} and {value}"
                        ));
                    }
                };
                if take_new {
                    held.insert(keyword.clone(), value.clone());
                }
            }
        }
    }
    Ok(())
}

fn parse_default(
    value_type: ValueType,
    text: &str,
    members: &[String],
) -> Result<Value, &'static str> {
    match value_type {
        ValueType::Integer => {
            let number: i64 = text.parse().map_err(|_unparsed| "is not an integer")?;
            if number.abs() > SAFE_INTEGER {
                return Err("is outside ±(2^53-1)");
            }
            Ok(json!(number))
        }
        ValueType::Number => {
            let number: f64 = text.parse().map_err(|_unparsed| "is not a number")?;
            serde_json::Number::from_f64(number)
                .map(Value::Number)
                .ok_or("is not finite")
        }
        ValueType::Enum => {
            if members.iter().any(|member| member == text) {
                Ok(json!(text))
            } else {
                Err("is not one of the possible values")
            }
        }
        ValueType::Json => match serde_json::from_str(text) {
            Ok(Value::Null) | Err(_) => Err("is not JSON, or is `null`"),
            Ok(value) => Ok(value),
        },
        ValueType::String | ValueType::Path => Ok(json!(text)),
        ValueType::Boolean => Err("is given to a boolean, which has none"),
    }
}

/// The typed `default` of `arg` (ATIP-0019 5.1): the clap default parsed with the argument's type (`"100"` is `100`); a
/// repeatable argument's default is an array of its element type; a comma list's default strings are split on `,` first,
/// as clap splits them (`default_values(["x,y"])` is `["x", "y"]`, ATIP-0033 3.2). `None` for no default.
fn typed_default(
    operation: &str,
    arg: &Arg,
    value_type: ValueType,
    repeatable: bool,
    comma_list: bool,
    members: &[String],
) -> Result<Option<Value>, Problem> {
    let raw = arg.get_default_values();
    if raw.is_empty() {
        return Ok(None);
    }
    let bad = |default: &str, reason: &'static str| Problem::BadDefault {
        operation: operation.to_string(),
        argument: shown(arg),
        default: default.to_string(),
        reason,
    };
    let mut parsed = Vec::with_capacity(raw.len());
    for value in raw {
        let Some(text) = value.to_str() else {
            return Err(bad(&value.to_string_lossy(), "is not UTF-8"));
        };
        let pieces: Box<dyn Iterator<Item = &str>> = if comma_list {
            Box::new(text.split(','))
        } else {
            Box::new(std::iter::once(text))
        };
        for piece in pieces {
            parsed.push(
                parse_default(value_type, piece, members).map_err(|reason| bad(piece, reason))?,
            );
        }
    }
    if repeatable {
        Ok(Some(Value::Array(parsed)))
    } else if parsed.len() == 1 {
        Ok(parsed.pop())
    } else {
        Err(bad(
            "several values",
            "has several values and the argument takes one",
        ))
    }
}

/// What kind of argument `arg` is by its action.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Switch,
    Count,
    Valued,
}

/// The argument object of `arg` of the operation `operation` (ATIP-0019 5.1). `position` is the zero-based rank of an
/// operand among the operation's operands and whether it is the last; `item` says the operation acts on one item (ATIP-0018 1.5). A reserved argument ([`reserved_argument`]) must have its fixed shape (an `id` of an operation on an item is its
/// first operand, every other one a flag), and merges its fixed domain into the one clap and the table give.
pub fn project(
    operation: &str,
    arg: &Arg,
    name: String,
    position: Option<(u32, bool)>,
    item: bool,
    rows: Rows<'_>,
) -> Result<Projected, Problem> {
    let unsupported = |shape: String| Problem::Unsupported {
        operation: operation.to_string(),
        argument: Some(shown(arg)),
        shape,
    };
    let table = |message: String| Problem::Table {
        operation: operation.to_string(),
        message: format!("`{}`: {message}", shown(arg)),
    };
    let positional = arg.is_positional();
    if !id::is_argument_name(&name) {
        return Err(unsupported(format!(
            "`{name}` is not an argument name (lower camelCase, ATIP-0018 1.4): give a lower kebab-case long option, or a snake_case id"
        )));
    }
    if matches!(name.as_str(), "json" | "input" | "help" | "version") {
        return Err(unsupported(format!(
            "`{name}` is reserved for the transport flag of that name (ATIP-0019 4.3)"
        )));
    }
    if name.len() > 2 && name.ends_with("Id") {
        return Err(unsupported(format!(
            "`{name}` ends in `Id`: an identifier argument is a bare noun (ATIP-0018 1.4)"
        )));
    }
    if !positional {
        match arg.get_long() {
            None => return Err(unsupported("an option has a long name: every non-positional argument is `--name` (ATIP-0033 1.2)".to_string())),
            Some(long) if id::flag_name(&name) != long => return Err(unsupported(format!("the long option is not the one the name `{name}` derives, `--{}` (ATIP-0033 1.2)", id::flag_name(&name)))),
            Some(_) => {}
        }
    }
    if arg.is_hide_set() {
        return Err(unsupported(
            "the argument is hidden: the catalog lists every argument the parser accepts"
                .to_string(),
        ));
    }
    if arg.get_all_aliases().is_some() || arg.get_all_short_aliases().is_some() {
        return Err(unsupported(
            "the argument has an alias: an argument has one name (ATIP-0004 4.1)".to_string(),
        ));
    }
    if arg.is_exclusive_set()
        || arg.is_last_set()
        || arg.is_trailing_var_arg_set()
        || arg.is_require_equals_set()
        || arg.get_value_terminator().is_some()
    {
        return Err(unsupported("exclusive, last, trailing_var_arg, require_equals and value_terminator have no place in the catalog's argv grammar (ATIP-0033 2)".to_string()));
    }
    let kind = match arg.get_action() {
        ArgAction::SetTrue => Kind::Switch,
        ArgAction::SetFalse => return Err(unsupported("a flag that sets `false` is no boolean argument (a boolean is `true` when its flag is given): name the flag for what it does".to_string())),
        ArgAction::Count => Kind::Count,
        ArgAction::Set | ArgAction::Append => Kind::Valued,
        other => return Err(unsupported(format!("the action {other:?} is no argument"))),
    };
    if positional && kind != Kind::Valued {
        return Err(unsupported(
            "an operand is never a boolean or a count (ATIP-0033 5.2 rule 1)".to_string(),
        ));
    }
    let (min, max) = arg
        .get_num_args()
        .map_or((1, 1), |range| (range.min_values(), range.max_values()));
    let repeatable = match kind {
        Kind::Valued if positional => {
            if max > 1 && (min > 1 || max != usize::MAX) {
                return Err(unsupported("an operand takes one word, or one or more (`num_args(1..)`): the catalog has no fixed or bounded number of words (ATIP-0033 3.1)".to_string()));
            }
            max > 1
        }
        Kind::Valued => {
            if (min, max) != (1, 1) {
                return Err(unsupported("an option takes exactly one value (`--name VALUE`) and is repeated for several: give `num_args(1)` (ATIP-0033 2)".to_string()));
            }
            matches!(arg.get_action(), ArgAction::Append)
        }
        Kind::Switch | Kind::Count => false,
    };
    if let Some((_, last)) = position
        && repeatable
        && !last
    {
        return Err(unsupported(
            "only the last operand takes several words (ATIP-0033 5.2 rule 1)".to_string(),
        ));
    }
    let comma_list = match arg.get_value_delimiter() {
        None => false,
        Some(',') if kind == Kind::Valued && repeatable && !positional => true,
        Some(',') => return Err(unsupported("a comma list is a repeatable option (`ArgAction::Append`, not an operand) (ATIP-0033 3.2)".to_string())),
        Some(other) => return Err(unsupported(format!("the value delimiter `{other}`: a comma list splits on `,` only (ATIP-0033 3.2)"))),
    };
    let members = if kind == Kind::Valued {
        possible_values(arg).map_err(&unsupported)?
    } else {
        Vec::new()
    };
    let read = match kind {
        Kind::Switch => Read::Known(ValueType::Boolean),
        Kind::Count => Read::Known(ValueType::Integer),
        Kind::Valued => match read_parser(arg).map_err(&unsupported)? {
            _ if !members.is_empty() => Read::Known(ValueType::Enum),
            read => read,
        },
    };
    let value_type = match (read, rows.value_type()) {
        (Read::Known(read), None) => read,
        (Read::Known(read), Some(told)) if read == told => read,
        (Read::Known(read), Some(told)) => {
            return Err(table(format!(
                "the table says `{}`, and clap reads `{}`",
                told.as_str(),
                read.as_str()
            )));
        }
        (Read::Text, None) => ValueType::String,
        (Read::Text, Some(told @ (ValueType::String | ValueType::Json | ValueType::Path))) => told,
        (Read::Text, Some(told)) => {
            return Err(table(format!(
                "the table says `{}` and clap reads text: only `string`, `json` and `path` are text",
                told.as_str()
            )));
        }
        (Read::Unknown, Some(told @ (ValueType::Boolean | ValueType::Enum))) => {
            return Err(table(format!(
                "a `{}` is told by the action or the possible values, not by the table",
                told.as_str()
            )));
        }
        (Read::Unknown, Some(told)) => told,
        (Read::Unknown, None) => {
            return Err(Problem::UnknownParser {
                operation: operation.to_string(),
                argument: arg
                    .get_long()
                    .map_or_else(|| arg.get_id().to_string(), str::to_string),
                parser: format!("{:?}", arg.get_value_parser()),
            });
        }
    };
    let reserved = reserved_argument(&name);
    if let Some(reserved) = reserved {
        let operand = name == "id" && item;
        let placed = if operand {
            position.is_some_and(|(at, _)| at == 0)
        } else {
            !positional
        };
        if !placed || value_type != reserved.value_type || repeatable != reserved.repeatable {
            return Err(unsupported(format!(
                "`{name}` is a reserved argument: {}{}, given {} (ATIP-0019 4.1, ATIP-0033 1)",
                if reserved.repeatable {
                    "a repeatable "
                } else {
                    ""
                },
                reserved.value_type.as_str(),
                if operand {
                    "as the first operand"
                } else {
                    "as a flag"
                }
            )));
        }
    }
    // The reserved shape of `id` on an item operation is required (ATIP-0018 1.5 and 2, ATIP-0019 4.1): the table or clap saying so is not needed,
    // and the table saying otherwise is refused.
    let fixed_required = name == "id" && item;
    if fixed_required && rows.required() == Some(false) {
        return Err(table(
            "the reserved argument `id` of an operation on an item is required: a table row cannot make it optional (ATIP-0018 1.5 and 2, ATIP-0019 4.1)"
                .to_string(),
        ));
    }
    let required = fixed_required || rows.required().unwrap_or_else(|| arg.is_required_set());
    if required && kind != Kind::Valued {
        return Err(unsupported(
            "a boolean or a count is never required (ATIP-0019 1.1)".to_string(),
        ));
    }
    let mut domain: Option<Value> = None;
    let mut parts: Vec<Value> = Vec::new();
    if kind == Kind::Count {
        parts.push(json!({ "minimum": 0 }));
    } else if value_type == ValueType::Integer {
        parts.extend(implicit_bounds(arg));
    }
    if let Some(fixed) = reserved.and_then(crate::catalog::ReservedArgument::domain) {
        parts.push(fixed);
    }
    if let Some(row) = rows.domain() {
        if !row.is_object() {
            return Err(table("a domain is a JSON object".to_string()));
        }
        parts.push(row.clone());
    }
    for part in parts {
        merge(&mut domain, part).map_err(&table)?;
    }
    if domain.is_some() && matches!(value_type, ValueType::Boolean | ValueType::Enum) {
        return Err(table(format!(
            "a `{}` has no domain (ATIP-0019 1.1)",
            value_type.as_str()
        )));
    }
    let default = if required || kind != Kind::Valued {
        None
    } else {
        typed_default(operation, arg, value_type, repeatable, comma_list, &members)?
    };
    let value_name = if kind == Kind::Valued {
        match arg.get_value_names() {
            Some([_, _, ..]) => {
                return Err(unsupported("an argument has one value name".to_string()));
            }
            Some([shown]) => {
                let shown = shown.as_str();
                if !is_value_name(shown) {
                    return Err(unsupported(format!(
                        "the value name `{shown}` is not upper case (`^[A-Z0-9_|:=@.-]*[A-Z][A-Z0-9_|:=@.-]*$`, ATIP-0033 3.1)"
                    )));
                }
                (shown != upper_snake(&name)).then(|| shown.to_string())
            }
            _ => None,
        }
    } else {
        None
    };
    let short = arg.get_short();
    if matches!(short, Some('h' | 'V')) {
        return Err(unsupported(
            "`-h` and `-V` are help and version (ATIP-0033 4)".to_string(),
        ));
    }
    let env = match arg.get_env() {
        None => None,
        Some(_) if positional => {
            return Err(unsupported(
                "an operand reads no environment variable (ATIP-0033 5.2 rule 1)".to_string(),
            ));
        }
        Some(variable) => match variable.to_str() {
            Some(variable) if is_env_name(variable) => Some(variable.to_string()),
            _ => {
                return Err(unsupported(format!(
                    "the environment variable {variable:?} is not `^[A-Z][A-Z0-9_]*$` (ATIP-0033 3.1)"
                )));
            }
        },
    };
    let cli = Cli {
        position: position.map(|(at, _)| at),
        variadic: positional && repeatable,
        short,
        value_name,
        env,
        comma_list,
        count: kind == Kind::Count,
        extensions: BTreeMap::new(),
    };
    let help = arg
        .get_help()
        .map(ToString::to_string)
        .filter(|text| !text.trim().is_empty());
    let help_missing = help.is_none();
    let mut argument = Argument::new(name, help.unwrap_or_default());
    argument.value_type = value_type;
    if value_type == ValueType::Enum {
        argument.possible_values = members;
    }
    argument.required = required;
    argument.repeatable = repeatable;
    argument.default = default;
    argument.default_note = rows.default_note().cloned();
    argument.domain = domain;
    argument.cli = (!cli.is_empty()).then_some(cli);
    argument.extensions = rows.extensions();
    Ok(Projected {
        argument,
        help_missing,
    })
}

#[cfg(test)]
mod tests {
    use clap::{Command, value_parser};

    use super::*;

    fn parse_id(text: &str) -> Result<String, String> {
        Ok(text.to_string())
    }

    fn project_one(arg: Arg) -> Result<Projected, Problem> {
        let mut cmd = Command::new("run").disable_help_flag(true).arg(arg);
        cmd.build();
        let arg = cmd
            .get_arguments()
            .find(|arg| !is_transport(arg))
            .expect("the command has its argument");
        project("run", arg, name_of(arg), None, false, Rows::default())
    }

    #[test]
    fn value_types_come_from_the_action_and_the_parser() {
        let cases: Vec<(Arg, ValueType)> = vec![
            (
                Arg::new("a").long("a").action(ArgAction::SetTrue),
                ValueType::Boolean,
            ),
            (
                Arg::new("a").long("a").action(ArgAction::Count),
                ValueType::Integer,
            ),
            (
                Arg::new("a")
                    .long("a")
                    .value_parser(value_parser!(u64).range(1..)),
                ValueType::Integer,
            ),
            (
                Arg::new("a").long("a").value_parser(value_parser!(i32)),
                ValueType::Integer,
            ),
            (
                Arg::new("a").long("a").value_parser(value_parser!(f64)),
                ValueType::Number,
            ),
            (
                Arg::new("a").long("a").value_parser(value_parser!(PathBuf)),
                ValueType::Path,
            ),
            (
                Arg::new("a").long("a").value_parser(["x", "y"]),
                ValueType::Enum,
            ),
            (Arg::new("a").long("a"), ValueType::String),
        ];
        for (arg, expected) in cases {
            let projected = project_one(arg).expect("a readable argument");
            assert_eq!(projected.argument.value_type, expected);
        }
    }

    #[test]
    fn integer_parsers_carry_their_type_s_bounds_as_the_domain() {
        for (arg, domain) in [
            (
                Arg::new("a").long("a").value_parser(value_parser!(u8)),
                Some(json!({"minimum": 0, "maximum": 255})),
            ),
            (
                Arg::new("a").long("a").value_parser(value_parser!(i16)),
                Some(json!({"minimum": -32768, "maximum": 32767})),
            ),
            (
                Arg::new("a").long("a").value_parser(value_parser!(u32)),
                Some(json!({"minimum": 0, "maximum": 4_294_967_295_u64})),
            ),
            (
                Arg::new("a").long("a").value_parser(value_parser!(u64)),
                Some(json!({"minimum": 0})),
            ),
            (
                Arg::new("a").long("a").value_parser(value_parser!(i64)),
                None,
            ),
            (
                Arg::new("a").long("a").action(ArgAction::Count),
                Some(json!({"minimum": 0})),
            ),
        ] {
            assert_eq!(
                project_one(arg).expect("an integer").argument.domain,
                domain
            );
        }
    }

    #[test]
    fn a_custom_parser_without_a_table_entry_fails_and_with_one_passes() {
        let who = || Arg::new("who").long("who").value_parser(parse_id);
        let problem = project_one(who()).expect_err("an unlisted custom parser is refused");
        assert!(
            matches!(&problem, Problem::UnknownParser { argument, .. } if argument == "who"),
            "{problem}"
        );
        let mut cmd = Command::new("run").arg(who());
        cmd.build();
        let arg = cmd
            .get_arguments()
            .find(|arg| arg.get_id() == "who")
            .expect("who");
        let row = ArgRow::new().value_type(ValueType::String);
        let told = project(
            "run",
            arg,
            name_of(arg),
            None,
            false,
            Rows {
                tool: None,
                op: Some(&row),
            },
        )
        .expect("the table types the parser");
        assert_eq!(told.argument.value_type, ValueType::String);
    }

    #[test]
    fn a_table_entry_may_not_contradict_what_clap_reads() {
        let mut cmd =
            Command::new("run").arg(Arg::new("n").long("n").value_parser(value_parser!(u32)));
        cmd.build();
        let arg = cmd
            .get_arguments()
            .find(|arg| arg.get_id() == "n")
            .expect("n");
        let row = ArgRow::new().value_type(ValueType::String);
        let error = project(
            "run",
            arg,
            name_of(arg),
            None,
            false,
            Rows {
                tool: Some(&row),
                op: None,
            },
        )
        .expect_err("a u32 is no string");
        assert!(
            error.to_string().contains("clap reads `integer`"),
            "{error}"
        );
    }

    #[test]
    fn a_default_is_parsed_with_its_type_and_one_that_does_not_parse_fails() {
        let typed = Arg::new("limit")
            .long("limit")
            .value_parser(value_parser!(u64))
            .default_value("100");
        assert_eq!(
            project_one(typed).expect("typed").argument.default,
            Some(json!(100))
        );
        for (arg, reason) in [
            (
                Arg::new("n")
                    .long("n")
                    .value_parser(value_parser!(u64))
                    .default_value("many"),
                "is not an integer",
            ),
            (
                Arg::new("n")
                    .long("n")
                    .default_value("9007199254740993")
                    .value_parser(value_parser!(i64)),
                "is outside ±(2^53-1)",
            ),
            (
                Arg::new("e")
                    .long("e")
                    .value_parser(["a", "b"])
                    .default_value("c"),
                "is not one of the possible values",
            ),
        ] {
            let problem = project_one(arg).expect_err("a default that does not parse");
            assert!(
                matches!(&problem, Problem::BadDefault { reason: found, .. } if *found == reason),
                "{problem}"
            );
        }
    }

    #[test]
    fn a_required_argument_has_no_default_and_a_repeatable_one_has_an_array() {
        let required = Arg::new("n")
            .long("n")
            .required(true)
            .value_parser(value_parser!(u32))
            .default_value("3");
        assert_eq!(
            project_one(required).expect("required").argument.default,
            None
        );
        let tags = Arg::new("tag")
            .long("tag")
            .action(ArgAction::Append)
            .value_delimiter(',')
            .default_values(["x,y", "z"]);
        let projected = project_one(tags).expect("a comma list");
        assert_eq!(projected.argument.default, Some(json!(["x", "y", "z"])));
        assert!(
            projected.argument.repeatable
                && projected.argument.cli.is_some_and(|cli| cli.comma_list)
        );
    }

    #[test]
    fn a_clap_shape_the_catalog_cannot_say_is_refused() {
        for (arg, shape) in [
            (
                Arg::new("a").long("a").action(ArgAction::SetFalse),
                "sets `false`",
            ),
            (
                Arg::new("a").long("a").value_parser(value_parser!(bool)),
                "`true` or `false`",
            ),
            (Arg::new("a").long("a").alias("b"), "alias"),
            (Arg::new("a").long("a").hide(true), "hidden"),
            (Arg::new("a").short('a'), "long name"),
            (Arg::new("a").long("a").num_args(2), "exactly one value"),
            (
                Arg::new("a")
                    .long("a")
                    .value_delimiter(';')
                    .action(ArgAction::Append),
                "splits on `,` only",
            ),
            (
                Arg::new("a").long("a").value_delimiter(','),
                "repeatable option",
            ),
            (Arg::new("a").long("a").value_name("who"), "not upper case"),
            (
                Arg::new("a")
                    .long("a")
                    .required(true)
                    .action(ArgAction::SetTrue),
                "never required",
            ),
            (Arg::new("a").long("a").short('h'), "help and version"),
            (Arg::new("member_id").long("member-id"), "ends in `Id`"),
            (
                Arg::new("a")
                    .long("a")
                    .value_parser(["x", "y"])
                    .ignore_case(true),
                "ignoring case",
            ),
            (
                Arg::new("limit").long("limit").action(ArgAction::SetTrue),
                "reserved argument",
            ),
        ] {
            let problem = project_one(arg).expect_err("a shape the catalog cannot say");
            assert!(problem.to_string().contains(shape), "{shape}: {problem}");
        }
    }

    #[test]
    fn the_placeholder_is_left_out_when_it_is_the_name_in_upper_snake_case() {
        for (arg, value_name) in [
            (
                Arg::new("for_agent")
                    .long("for-agent")
                    .value_name("FOR_AGENT"),
                None,
            ),
            (Arg::new("for_agent").long("for-agent"), None),
            (
                Arg::new("for_agent").long("for-agent").value_name("WHO"),
                Some("WHO"),
            ),
            (Arg::new("n").long("n").action(ArgAction::SetTrue), None),
        ] {
            let projected = project_one(arg).expect("an argument");
            assert_eq!(
                projected
                    .argument
                    .cli
                    .and_then(|cli| cli.value_name)
                    .as_deref(),
                value_name
            );
        }
    }
}
