//! The reserved arguments (ATIP-0018 and the bindings) and the error codes an operation implies.

use serde_json::{Map, Value, json};

use super::arguments::name_of;
use super::{ID_PATTERN, IDEMPOTENCY_KEY_PATTERN};
use crate::doc::ValueType;

/// One reserved argument (ATIP-0019 4.1): its fixed shape, whether it is a control argument, and the core code an operation
/// that declares it can emit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReservedArgument {
    pub name: &'static str,
    pub value_type: ValueType,
    pub repeatable: bool,
    /// The `domain.minimum` the shape fixes (`limit`).
    pub minimum: Option<i64>,
    /// The `domain.pattern` the shape fixes (`id`, `parent`, `idempotencyKey`).
    pub pattern: Option<&'static str>,
    /// One of the six control arguments (ATIP-0019 4.2).
    pub control: bool,
    /// The core code the feature implies (ATIP-0022 5.2).
    pub code: Option<&'static str>,
}

const fn reserved(
    name: &'static str,
    value_type: ValueType,
    control: bool,
    code: Option<&'static str>,
) -> ReservedArgument {
    ReservedArgument {
        name,
        value_type,
        repeatable: false,
        minimum: None,
        pattern: None,
        control,
        code,
    }
}

/// The reserved arguments of ATIP-0019 4.1, in the spec's order.
pub const RESERVED_ARGUMENTS: [ReservedArgument; 15] = [
    ReservedArgument {
        pattern: Some(ID_PATTERN),
        ..reserved("id", ValueType::String, false, None)
    },
    ReservedArgument {
        pattern: Some(ID_PATTERN),
        ..reserved("parent", ValueType::String, false, None)
    },
    reserved("where", ValueType::Json, false, None),
    ReservedArgument {
        repeatable: true,
        ..reserved("sort", ValueType::String, false, None)
    },
    reserved("include", ValueType::Json, false, None),
    reserved("commit", ValueType::Boolean, true, Some("PLAN_STALE")),
    reserved("planDigest", ValueType::String, true, Some("PLAN_STALE")),
    ReservedArgument {
        minimum: Some(1),
        ..reserved("limit", ValueType::Integer, true, None)
    },
    reserved("cursor", ValueType::String, true, Some("CURSOR_INVALID")),
    reserved("all", ValueType::Boolean, true, None),
    ReservedArgument {
        repeatable: true,
        ..reserved("fields", ValueType::String, true, None)
    },
    reserved("dryRun", ValueType::Boolean, false, None),
    ReservedArgument {
        pattern: Some(IDEMPOTENCY_KEY_PATTERN),
        ..reserved(
            "idempotencyKey",
            ValueType::String,
            false,
            Some("IDEMPOTENCY_KEY_CONFLICT"),
        )
    },
    reserved("wait", ValueType::Boolean, false, None),
    reserved("timeout", ValueType::String, false, None),
];

/// The reserved argument named `name`.
pub fn reserved_argument(name: &str) -> Option<&'static ReservedArgument> {
    RESERVED_ARGUMENTS
        .iter()
        .find(|reserved| reserved.name == name)
}

impl ReservedArgument {
    /// The `domain` the shape fixes, `None` when it fixes none.
    pub fn domain(&self) -> Option<Value> {
        let mut domain = Map::new();
        if let Some(minimum) = self.minimum {
            domain.insert("minimum".into(), json!(minimum));
        }
        if let Some(pattern) = self.pattern {
            domain.insert("pattern".into(), json!(pattern));
        }
        (!domain.is_empty()).then_some(Value::Object(domain))
    }

    /// The argument object of the bare shape: `{name, valueType, repeatable?, domain?}`.
    pub fn to_value(&self) -> Value {
        let mut argument = Map::new();
        argument.insert("name".into(), json!(self.name));
        argument.insert("valueType".into(), json!(self.value_type.as_str()));
        if self.repeatable {
            argument.insert("repeatable".into(), json!(true));
        }
        if let Some(domain) = self.domain() {
            argument.insert("domain".into(), domain);
        }
        Value::Object(argument)
    }
}

/// The core codes an operation leaves implied (ATIP-0022 5.2): the ones every operation has, the code of each reserved
/// argument it declares, and `BATCH_INCOMPLETE` for a CLI batch. `arguments` is its full argument set.
pub fn implied_codes(operation: &Value, arguments: &[Value]) -> Vec<&'static str> {
    let mut codes = vec![
        "INPUT_INVALID",
        "INPUT_CONFLICT",
        "INPUT_TOO_LARGE",
        "OPERATION_NOT_FOUND",
        "OPERATION_REQUIRED",
        "AUTHENTICATION_REQUIRED",
        "INTERNAL",
    ];
    for argument in arguments {
        if let Some(code) = reserved_argument(name_of(argument)).and_then(|reserved| reserved.code)
            && !codes.contains(&code)
        {
            codes.push(code);
        }
    }
    if operation["input"]["batch"] == json!(true) {
        codes.push("BATCH_INCOMPLETE");
    }
    codes
}
