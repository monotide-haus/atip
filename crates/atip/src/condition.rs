//! Codes and conditions (ATIP-0002 2, 4): the condition of a code fixes `refused` and the default `retryable`.
//!
//! [`Condition`] is the sixteen conditions with their `refused` and default retryability; [`CORE_CODES`] the twelve
//! codes every tool shares; [`condition_of`] reads a code's condition (a core code's, else the `<SUBJECT>_<CONDITION>`
//! suffix); [`registration_problem`] is the rule over one registry row (ATIP-0002 2.3, 5.1, ATIP-0002 7 rule 13); and
//! [`CodeInfo::of`] builds a tool's own row from its code and condition, so that `refused` and `retryable` are the
//! condition's and never a call site's. Whether a subject is a noun and not a verb is the author's judgement.

use crate::error::{CodeInfo, ReasonInfo};

/// The tool's own code for a request without the key its operation requires, where the operation lists it (ATIP-0043 1
/// step 10).
pub(crate) const KEY_REQUIRED: &str = "IDEMPOTENCY_KEY_REQUIRED";

/// One of the sixteen conditions of ATIP-0002 2.2.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Condition {
    Invalid,
    Required,
    NotFound,
    Exists,
    Conflict,
    Stale,
    Expired,
    Denied,
    Unsupported,
    TooLarge,
    Limited,
    Corrupt,
    Unavailable,
    Failed,
    Incomplete,
    Timeout,
}

impl Condition {
    /// Every condition, in the order of ATIP-0002 2.2.
    pub const ALL: [Condition; 16] = [
        Condition::Invalid,
        Condition::Required,
        Condition::NotFound,
        Condition::Exists,
        Condition::Conflict,
        Condition::Stale,
        Condition::Expired,
        Condition::Denied,
        Condition::Unsupported,
        Condition::TooLarge,
        Condition::Limited,
        Condition::Corrupt,
        Condition::Unavailable,
        Condition::Failed,
        Condition::Incomplete,
        Condition::Timeout,
    ];

    /// The last word(s) of a code with this condition: `NOT_FOUND`.
    pub const fn suffix(self) -> &'static str {
        match self {
            Condition::Invalid => "INVALID",
            Condition::Required => "REQUIRED",
            Condition::NotFound => "NOT_FOUND",
            Condition::Exists => "EXISTS",
            Condition::Conflict => "CONFLICT",
            Condition::Stale => "STALE",
            Condition::Expired => "EXPIRED",
            Condition::Denied => "DENIED",
            Condition::Unsupported => "UNSUPPORTED",
            Condition::TooLarge => "TOO_LARGE",
            Condition::Limited => "LIMITED",
            Condition::Corrupt => "CORRUPT",
            Condition::Unavailable => "UNAVAILABLE",
            Condition::Failed => "FAILED",
            Condition::Incomplete => "INCOMPLETE",
            Condition::Timeout => "TIMEOUT",
        }
    }

    /// Whether a code of this condition is a refusal: every condition but `FAILED`, `INCOMPLETE` and `TIMEOUT`, which
    /// say the operation ran.
    pub const fn refused(self) -> bool {
        !matches!(
            self,
            Condition::Failed | Condition::Incomplete | Condition::Timeout
        )
    }

    /// The default retryability: `LIMITED`, `UNAVAILABLE` and `TIMEOUT` are retryable, every other condition is not.
    pub const fn retryable(self) -> bool {
        matches!(
            self,
            Condition::Limited | Condition::Unavailable | Condition::Timeout
        )
    }

    /// Whether a code of this condition MAY be registered with either retryability (ATIP-0002 2.3): `FAILED`, `INCOMPLETE`
    /// and `TIMEOUT`, retryable exactly when repeating the same request is safe.
    pub const fn retryable_either_way(self) -> bool {
        !self.refused()
    }

    /// The condition whose [`suffix`](Self::suffix) is `word`.
    pub fn parse(word: &str) -> Option<Condition> {
        Condition::ALL
            .into_iter()
            .find(|condition| condition.suffix() == word)
    }

    /// The subject and the condition of `code`, or `None` when the name does not follow the grammar of ATIP-0002 2.1: a
    /// non-empty subject (`UPPER *( UPPER / DIGIT ) *( "_" 1*( UPPER / DIGIT ) )`), an underscore and one of the
    /// sixteen conditions. A core code's name is read like any other here; [`condition_of`] gives a core code's own.
    pub fn of_code(code: &str) -> Option<(&str, Condition)> {
        Condition::ALL.into_iter().find_map(|condition| {
            let subject = code.strip_suffix(condition.suffix())?.strip_suffix('_')?;
            is_subject(subject.as_bytes()).then_some((subject, condition))
        })
    }
}

/// One of the twelve core codes of ATIP-0002 4.1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CoreCode {
    pub code: &'static str,
    /// The condition the code has; `INTERNAL` and `UNVERIFIABLE` have none.
    pub condition: Option<Condition>,
    pub refused: bool,
    pub retryable: bool,
}

const fn core(code: &'static str, condition: Condition) -> CoreCode {
    CoreCode {
        code,
        condition: Some(condition),
        refused: condition.refused(),
        retryable: false,
    }
}

/// The core codes every tool uses for their situations and registers when it can emit them (ATIP-0002 4.1), in the
/// order of the spec's table.
pub const CORE_CODES: [CoreCode; 12] = [
    core("INPUT_INVALID", Condition::Invalid),
    core("INPUT_CONFLICT", Condition::Conflict),
    core("INPUT_TOO_LARGE", Condition::TooLarge),
    core("OPERATION_NOT_FOUND", Condition::NotFound),
    core("OPERATION_REQUIRED", Condition::Required),
    core("AUTHENTICATION_REQUIRED", Condition::Required),
    core("PLAN_STALE", Condition::Stale),
    core("CURSOR_INVALID", Condition::Invalid),
    core("IDEMPOTENCY_KEY_CONFLICT", Condition::Conflict),
    core("BATCH_INCOMPLETE", Condition::Incomplete),
    CoreCode {
        code: "INTERNAL",
        condition: None,
        refused: false,
        retryable: false,
    },
    CoreCode {
        code: "UNVERIFIABLE",
        condition: None,
        refused: false,
        retryable: false,
    },
];

/// The core codes every error registry holds, whatever the tool offers (ATIP-0002 5.1).
pub const UNIVERSAL_CODES: [&str; 6] = [
    "INPUT_INVALID",
    "INPUT_TOO_LARGE",
    "OPERATION_NOT_FOUND",
    "OPERATION_REQUIRED",
    "AUTHENTICATION_REQUIRED",
    "INTERNAL",
];

/// The core code named `code`.
pub fn core_code(code: &str) -> Option<&'static CoreCode> {
    CORE_CODES.iter().find(|core| core.code == code)
}

/// The condition of `code`: a core code's own (none for `INTERNAL` and `UNVERIFIABLE`), else the suffix of a name that
/// follows the grammar of ATIP-0002 2.1. `None` also for a name that follows neither.
pub fn condition_of(code: &str) -> Option<Condition> {
    match core_code(code) {
        Some(core) => core.condition,
        None => Condition::of_code(code).map(|(_, condition)| condition),
    }
}

/// Whether a failure with `code` is a refusal, as its condition fixes it: a core code's `refused`, else its condition's;
/// `None` for a name the grammar does not read.
pub fn is_refusal(code: &str) -> Option<bool> {
    match core_code(code) {
        Some(core) => Some(core.refused),
        None => Condition::of_code(code).map(|(_, condition)| condition.refused()),
    }
}

/// Whether `code` is a finer input code a tool registers in place of `INPUT_INVALID` (ATIP-0002 4.2): no core code, and
/// of the condition `INVALID` or `REQUIRED`.
pub fn is_finer_input_code(code: &str) -> bool {
    core_code(code).is_none()
        && matches!(
            condition_of(code),
            Some(Condition::Invalid | Condition::Required)
        )
}

/// What is wrong with one row of the error registry (ATIP-0002 2.3, 4.1, 5.2; ATIP-0002 7 rule 13): a core code
/// registered with another `refused` or `retryable` than the core table's; a tool's own code that is not
/// `<SUBJECT>_<CONDITION>`; or one whose `refused` is not its condition's, or whose `retryable` is not the condition's
/// default (a `FAILED`, `INCOMPLETE` or `TIMEOUT` code is registered either way). `None` when the row is right.
pub fn registration_problem(code: &str, refused: bool, retryable: bool) -> Option<String> {
    if let Some(core) = core_code(code) {
        return (refused != core.refused || retryable != core.retryable).then(|| {
            format!(
                "{code} is registered refused {refused}, retryable {retryable}; the core code is refused {}, retryable {}",
                core.refused, core.retryable
            )
        });
    }
    let Some((_, condition)) = Condition::of_code(code) else {
        return Some(format!(
            "{code} is neither a core code nor <SUBJECT>_<CONDITION> with one of the conditions {}",
            Condition::ALL.map(Condition::suffix).join(", ")
        ));
    };
    if refused != condition.refused() {
        return Some(format!(
            "{code} is registered refused {refused}, but its condition {} fixes {}",
            condition.suffix(),
            condition.refused()
        ));
    }
    (!condition.retryable_either_way() && retryable != condition.retryable()).then(|| {
        format!(
            "{code} is registered retryable {retryable}, but its condition {} fixes {}",
            condition.suffix(),
            condition.retryable()
        )
    })
}

/// Whether `subject` is a subject of ATIP-0002 2.1: non-empty, starts with `A-Z`, then `A-Z`, `0-9` and single `_` between
/// words, no `_` at either end. A `const fn`, so that [`CodeInfo::of`] checks a static table at compile time.
const fn is_subject(subject: &[u8]) -> bool {
    if subject.is_empty() || !subject[0].is_ascii_uppercase() || subject[subject.len() - 1] == b'_'
    {
        return false;
    }
    let mut at = 1;
    while at < subject.len() {
        let byte = subject[at];
        let word_byte = byte.is_ascii_uppercase() || byte.is_ascii_digit();
        if !(word_byte || (byte == b'_' && subject[at - 1] != b'_')) {
            return false;
        }
        at += 1;
    }
    true
}

const fn bytes_equal(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut at = 0;
    while at < a.len() {
        if a[at] != b[at] {
            return false;
        }
        at += 1;
    }
    true
}

/// Whether `code` is `<subject>_<suffix of condition>` with a subject of ATIP-0002 2.1.
const fn names_condition(code: &str, condition: Condition) -> bool {
    let (code, suffix) = (code.as_bytes(), condition.suffix().as_bytes());
    if code.len() <= suffix.len() + 1 || code[code.len() - suffix.len() - 1] != b'_' {
        return false;
    }
    let (subject, tail) = code.split_at(code.len() - suffix.len() - 1);
    let (_, word) = tail.split_at(1);
    bytes_equal(word, suffix) && is_subject(subject)
}

/// The index of the core code `code` in [`CORE_CODES`], for a `const` context.
const fn core_index(code: &str) -> Option<usize> {
    let mut at = 0;
    while at < CORE_CODES.len() {
        if bytes_equal(CORE_CODES[at].code.as_bytes(), code.as_bytes()) {
            return Some(at);
        }
        at += 1;
    }
    None
}

impl CodeInfo {
    /// The row of a tool's own error code `code`, which is `<SUBJECT>_<CONDITION>` (ATIP-0002 2.1): its `refused` and its
    /// `retryable` are the condition's (ATIP-0002 2.2), never a call site's. A code that is not `<subject>_<suffix of
    /// condition>`, whose subject breaks the grammar, or that takes a core code's name does not build: in a `const` or
    /// `static` initializer that is a compile error, so a table of rows cannot hold one. A `FAILED`, `INCOMPLETE` or
    /// `TIMEOUT` code registered with the other retryability takes [`CodeInfo::of_retryable`].
    ///
    /// The name is written out in full because a `const` cannot join strings; naming the condition beside it is what lets
    /// the compiler check the one against the other.
    ///
    /// # Panics
    /// As above, when the arguments do not build a row (a compile error in a `const` context).
    pub const fn of(
        code: &'static str,
        condition: Condition,
        meaning: &'static str,
        fix: &'static str,
        reasons: &'static [ReasonInfo],
    ) -> CodeInfo {
        assert!(
            names_condition(code, condition),
            "the code is not <SUBJECT>_<CONDITION> with the condition given (ATIP-0002 2.1)"
        );
        assert!(
            core_index(code).is_none(),
            "a tool's own code never takes a core code's name (ATIP-0002 2.3)"
        );
        CodeInfo {
            code,
            refused: condition.refused(),
            retryable: condition.retryable(),
            verdict: false,
            meaning,
            fix,
            reasons,
        }
    }

    /// [`CodeInfo::of`] for a `FAILED`, `INCOMPLETE` or `TIMEOUT` code with the retryability the tool registers: `true`
    /// when repeating the same request is safe (it resumes, or an idempotency key reconciles it), else `false` (ATIP-0002 2.3). Any other condition has one retryability, so another value does not build.
    ///
    /// # Panics
    /// As [`CodeInfo::of`], and when the condition is a refusal and `retryable` is not its default.
    pub const fn of_retryable(
        code: &'static str,
        condition: Condition,
        retryable: bool,
        meaning: &'static str,
        fix: &'static str,
        reasons: &'static [ReasonInfo],
    ) -> CodeInfo {
        assert!(
            condition.retryable_either_way() || retryable == condition.retryable(),
            "only a FAILED, INCOMPLETE or TIMEOUT code may differ from the default retryability of its condition (ATIP-0002 2.3)"
        );
        let mut row = CodeInfo::of(code, condition, meaning, fix, reasons);
        row.retryable = retryable;
        row
    }

    /// The same row of a `FAILED` code registered with `verdict: true` (ATIP-0002 5.1): the operation ran to completion and
    /// the code reports a negative domain verdict (a check that found problems, a monitor wait whose work failed), which
    /// HTTP answers with `422` rather than `500`.
    ///
    /// # Panics
    /// When the code is not a `FAILED` code (a compile error in a `const` context).
    #[must_use]
    pub const fn verdict(mut self) -> CodeInfo {
        assert!(
            names_condition(self.code, Condition::Failed),
            "verdict is allowed only on a FAILED code (ATIP-0002 5.1)"
        );
        self.verdict = true;
        self
    }

    /// The row of the core code `code` (ATIP-0002 4.1), with the tool's own `meaning`, `fix` and reasons (the reserved
    /// reasons of ATIP-0002 4.3 where the tool emits them). `refused` and `retryable` are the core table's.
    ///
    /// # Panics
    /// When `code` is not a core code (a compile error in a `const` context).
    pub const fn core(
        code: &'static str,
        meaning: &'static str,
        fix: &'static str,
        reasons: &'static [ReasonInfo],
    ) -> CodeInfo {
        let Some(at) = core_index(code) else {
            panic!("the code is not a core code (ATIP-0002 4.1)")
        };
        CodeInfo {
            code: CORE_CODES[at].code,
            refused: CORE_CODES[at].refused,
            retryable: CORE_CODES[at].retryable,
            verdict: false,
            meaning,
            fix,
            reasons,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sixteen_conditions_fix_refused_and_the_default_retryability() {
        let ran: Vec<&str> = Condition::ALL
            .into_iter()
            .filter(|condition| !condition.refused())
            .map(Condition::suffix)
            .collect();
        assert_eq!(ran, ["FAILED", "INCOMPLETE", "TIMEOUT"]);
        let retryable: Vec<&str> = Condition::ALL
            .into_iter()
            .filter(|condition| condition.retryable())
            .map(Condition::suffix)
            .collect();
        assert_eq!(retryable, ["LIMITED", "UNAVAILABLE", "TIMEOUT"]);
        for condition in Condition::ALL {
            assert_eq!(Condition::parse(condition.suffix()), Some(condition));
        }
        assert_eq!(Condition::parse("REFUSED"), None);
    }

    #[test]
    fn a_code_is_read_as_subject_and_condition() {
        assert_eq!(
            Condition::of_code("FINDING_NOT_FOUND"),
            Some(("FINDING", Condition::NotFound))
        );
        assert_eq!(
            Condition::of_code("S3_BUCKET_UNAVAILABLE"),
            Some(("S3_BUCKET", Condition::Unavailable))
        );
        for bad in [
            "NOT_FOUND",
            "INVALID",
            "_INVALID",
            "FINDING_",
            "PROMOTE_REFUSED",
            "finding_invalid",
            "FINDING__INVALID",
            "3D_INVALID",
        ] {
            assert_eq!(Condition::of_code(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_core_code_has_its_own_condition_and_refused() {
        assert_eq!(
            condition_of("AUTHENTICATION_REQUIRED"),
            Some(Condition::Required)
        );
        assert_eq!(
            condition_of("BATCH_INCOMPLETE"),
            Some(Condition::Incomplete)
        );
        assert_eq!(condition_of("INTERNAL"), None);
        assert_eq!(is_refusal("INTERNAL"), Some(false));
        assert_eq!(is_refusal("UNVERIFIABLE"), Some(false));
        assert_eq!(is_refusal("BATCH_INCOMPLETE"), Some(false));
        assert_eq!(is_refusal("IDEMPOTENCY_KEY_CONFLICT"), Some(true));
        assert_eq!(is_refusal("LINT_FAILED"), Some(false));
        assert_eq!(is_refusal("STOPPED_MIDWAY"), None);
        assert!(UNIVERSAL_CODES.iter().all(|code| core_code(code).is_some()));
    }

    #[test]
    fn a_registry_row_follows_its_condition() {
        assert_eq!(registration_problem("FINDING_NOT_FOUND", true, false), None);
        assert_eq!(registration_problem("STORE_UNAVAILABLE", true, true), None);
        for retryable in [false, true] {
            for code in [
                "STORE_FAILED",
                "DEPLOYMENT_INCOMPLETE",
                "DEPLOYMENT_TIMEOUT",
            ] {
                assert_eq!(registration_problem(code, false, retryable), None);
            }
        }
        assert!(
            registration_problem("LINT_FAILED", true, false)
                .is_some_and(|problem| problem.contains("fixes false"))
        );
        assert!(registration_problem("STORE_UNAVAILABLE", true, false).is_some());
        assert!(registration_problem("PROMOTE_REFUSED", true, false).is_some());
        assert!(registration_problem("USAGE", true, false).is_some());
        assert_eq!(registration_problem("PLAN_STALE", true, false), None);
        assert!(registration_problem("INTERNAL", true, false).is_some());
    }

    #[test]
    fn a_row_takes_its_condition_s_refused_and_retryable() {
        let row = CodeInfo::of("STORE_UNAVAILABLE", Condition::Unavailable, "m", "f", &[]);
        assert!(row.refused && row.retryable);
        let ran = CodeInfo::of_retryable(
            "SYNC_INCOMPLETE",
            Condition::Incomplete,
            true,
            "m",
            "f",
            &[],
        );
        assert!(!ran.refused && ran.retryable);
        let core = CodeInfo::core("BATCH_INCOMPLETE", "m", "f", &[]);
        assert!(!core.refused && !core.retryable);
    }
}
