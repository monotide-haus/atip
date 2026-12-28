//! Each binding's outcome signal (ATIP-0011 Table T3, ATIP-0014 Table T3, ATIP-0013 Table T3): the CLI exit status, the HTTP status, MCP's `isError`.
//!
//! Every answer has one [`Outcome`] (success, a failure after the operation ran, or a refusal), read from `ok` and
//! `error.refused`; the CLI maps it to an exit status ([`Outcome::exit`]) and MCP to `isError`
//! ([`Outcome::is_error`]). HTTP maps a failure by its code, its condition, its registered `verdict` and, for
//! `INPUT_INVALID` and `EXPIRED`, its `reason` and `field` ([`failure_status`]); a derived OpenAPI document lists every
//! status a code can map to ([`code_statuses`]) with the fixed description of ATIP-0052 Table T12 ([`status_description`]).

use crate::condition::Condition;
use crate::condition::condition_of;
use crate::error::Error;
use crate::schema::CONTRACT_VERSION;

/// The CLI exit status of a success (ATIP-0011 1.1).
pub const EXIT_SUCCESS: u8 = 0;
/// The CLI exit status of a failure after the operation ran (`error.refused: false`).
pub const EXIT_FAILED: u8 = 1;
/// The CLI exit status of a refusal (`error.refused: true`).
pub const EXIT_REFUSED: u8 = 2;

/// What happened, on every binding (core 1.3): `ok` and, on failure, `error.refused`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// `ok: true`.
    Success,
    /// `ok: false`, `error.refused: false`: the operation ran, and its answer is negative, incomplete or timed out.
    Failed,
    /// `ok: false`, `error.refused: true`: the operation did not start, and nothing changed.
    Refused,
}

impl Outcome {
    /// The outcome of an answer: `refused` is read only on a failure.
    pub const fn of(ok: bool, refused: bool) -> Outcome {
        match (ok, refused) {
            (true, _) => Outcome::Success,
            (false, false) => Outcome::Failed,
            (false, true) => Outcome::Refused,
        }
    }

    /// The CLI exit status (ATIP-0011 1.1, Table T3): 0, 1 or 2.
    pub const fn exit(self) -> u8 {
        match self {
            Outcome::Success => EXIT_SUCCESS,
            Outcome::Failed => EXIT_FAILED,
            Outcome::Refused => EXIT_REFUSED,
        }
    }

    /// The MCP `isError` of a `tools/call` result (ATIP-0013 3): true for every failure.
    pub const fn is_error(self) -> bool {
        !matches!(self, Outcome::Success)
    }
}

/// The reasons of `INPUT_INVALID` that say the HTTP request frame itself is malformed: `400`, every other is `422`
/// except `BODY_TIMEOUT`, which is `408` (ATIP-0014 4 note 1).
pub const FRAMING_REASONS: [&str; 3] = ["SYNTAX", "NOT_JSON", "NOT_OBJECT"];

/// The reason of `INPUT_INVALID` for a request body not complete in the time a server bounds: `408` (ATIP-0038 2.1).
pub const BODY_TIMEOUT: &str = "BODY_TIMEOUT";

/// The HTTP status of a condition with no other fact to read (ATIP-0014 3, Table T3); `FAILED` is `500` here, `422`
/// for a verdict.
pub const fn condition_status(condition: Condition) -> u16 {
    match condition {
        Condition::Invalid => 422,
        Condition::Required => 400,
        Condition::Denied => 403,
        Condition::NotFound => 404,
        Condition::Exists | Condition::Conflict | Condition::Stale | Condition::Expired => 409,
        Condition::TooLarge => 413,
        Condition::Limited => 429,
        Condition::Corrupt | Condition::Failed | Condition::Incomplete => 500,
        Condition::Unsupported => 501,
        Condition::Unavailable => 503,
        // a TIMEOUT code makes a tool declare 2.1 ([`crate::Catalog::contract_version`]), which answers it 503
        Condition::Timeout => 503,
    }
}

/// The HTTP status of a `TIMEOUT` failure of a tool that declares the contract `minor` (ATIP-0014 3, Table T3): `503`,
/// and `504` for one that declares `2.0`. A tool of this crate that registers such a code declares `2.1`; `504` is what
/// a reader of another tool expects.
pub fn timeout_status(minor: &str) -> u16 {
    if minor == CONTRACT_VERSION {
        504
    } else {
        condition_status(Condition::Timeout)
    }
}

/// The HTTP status of a failure (ATIP-0014 3, Table T3, and ATIP-0014 4 note 1): `401` for `AUTHENTICATION_REQUIRED`;
/// `400` for `INPUT_INVALID` with a framing reason (`SYNTAX`, `NOT_JSON`, `NOT_OBJECT`), `408` with `BODY_TIMEOUT` and `422` for any other;
/// `410` for an `EXPIRED` code on `/id` and `409` on anything else; `422` for a `FAILED` verdict and `UNVERIFIABLE`;
/// else the status of the code's condition; `500` for `INTERNAL` and a code no condition reads. A `405` or `415` of the
/// request frame is the binding's, not a code's.
pub fn failure_status(error: &Error) -> u16 {
    let code = error.code();
    if code == "AUTHENTICATION_REQUIRED" {
        return 401;
    }
    if code == "INPUT_INVALID" {
        return match error.reason_name() {
            Some(reason) if FRAMING_REASONS.contains(&reason) => 400,
            Some(BODY_TIMEOUT) => 408,
            _ => 422,
        };
    }
    if error.verdict() {
        return 422;
    }
    match condition_of(code) {
        Some(Condition::Expired) if error.field_pointer() == Some("/id") => 410,
        Some(condition) => condition_status(condition),
        None => 500,
    }
}

/// Every HTTP status a failure with `code` can map to, ascending (ATIP-0014 Table T3), for the responses of a derived OpenAPI
/// document (ATIP-0052 1.1): `INPUT_INVALID` is `400` or `422`; an `EXPIRED` code is `409`, or `410` as well on an
/// operation that takes an item `id` (`item`); a `FAILED` code registered as a `verdict` is `422`.
pub fn code_statuses(code: &str, verdict: bool, item: bool) -> Vec<u16> {
    match code {
        "AUTHENTICATION_REQUIRED" => return vec![401],
        "INPUT_INVALID" => return vec![400, 422],
        "OPERATION_REQUIRED" => return vec![400],
        "UNVERIFIABLE" => return vec![422],
        _ => {}
    }
    match condition_of(code) {
        Some(Condition::Expired) if item => vec![409, 410],
        Some(Condition::Failed) if verdict => vec![422],
        Some(condition) => vec![condition_status(condition)],
        None => vec![500],
    }
}

/// The fixed description of an HTTP status in a derived OpenAPI document (ATIP-0052 1.1, Table T12); `None` for a
/// status the table does not list.
pub const fn status_description(status: u16) -> Option<&'static str> {
    Some(match status {
        200 => "Success",
        201 => "Created",
        202 => "Accepted: the work was started and is not done",
        400 => "Refused: malformed request frame or missing prerequisite",
        401 => "Refused: authentication is required",
        403 => "Refused: the caller is not permitted",
        404 => "Refused: a named object or route does not exist",
        409 => "Refused: the request conflicts with the target's state or an earlier answer",
        410 => "Refused: the target item has expired",
        413 => "Refused: the request is too large or too complex",
        415 => "Refused: the media type is not application/json",
        422 => "Unprocessable: an argument value is invalid or a check verdict is negative",
        429 => "Refused: rate or quota limit exceeded; repeat after Retry-After",
        500 => "The operation failed, or the tool did",
        501 => "Refused: not supported here",
        503 => "Refused: unavailable now; repeat later",
        504 => "The wait ran out of time",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::CodeInfo;

    #[test]
    fn the_outcome_maps_to_the_exit_and_is_error() {
        assert_eq!(Outcome::of(true, true).exit(), 0);
        assert_eq!(Outcome::of(false, false).exit(), 1);
        assert_eq!(Outcome::of(false, true).exit(), 2);
        assert!(!Outcome::Success.is_error());
        assert!(Outcome::Failed.is_error() && Outcome::Refused.is_error());
    }

    #[test]
    fn a_failure_s_http_status_follows_table_t3() {
        let row =
            |code: &'static str, condition: Condition| CodeInfo::of(code, condition, "m", "f", &[]);
        let cases = [
            (Error::core("INPUT_INVALID", "m").reason("SYNTAX"), 400),
            (Error::core("INPUT_INVALID", "m").reason("NOT_OBJECT"), 400),
            (
                Error::core("INPUT_INVALID", "m").reason("INVALID_VALUE"),
                422,
            ),
            (Error::core("CURSOR_INVALID", "m"), 422),
            (Error::core("OPERATION_REQUIRED", "m"), 400),
            (Error::core("AUTHENTICATION_REQUIRED", "m"), 401),
            (
                Error::new(&row("DEPLOY_DENIED", Condition::Denied), "m"),
                403,
            ),
            (Error::core("OPERATION_NOT_FOUND", "m"), 404),
            (Error::core("PLAN_STALE", "m"), 409),
            (
                Error::new(&row("DEPLOYMENT_EXPIRED", Condition::Expired), "m").field("/id"),
                410,
            ),
            (
                Error::new(&row("LEASE_EXPIRED", Condition::Expired), "m").field("/lease"),
                409,
            ),
            (Error::core("INPUT_TOO_LARGE", "m"), 413),
            (
                Error::new(&row("RATE_LIMITED", Condition::Limited), "m"),
                429,
            ),
            (
                Error::new(&row("STORE_CORRUPT", Condition::Corrupt), "m"),
                500,
            ),
            (
                Error::new(&row("BUILD_FAILED", Condition::Failed), "m"),
                500,
            ),
            (
                Error::new(&row("LINT_FAILED", Condition::Failed).verdict(), "m"),
                422,
            ),
            (Error::core("UNVERIFIABLE", "m"), 422),
            (Error::core("INTERNAL", "m"), 500),
            (
                Error::new(&row("FEATURE_UNSUPPORTED", Condition::Unsupported), "m"),
                501,
            ),
            (
                Error::new(&row("STORE_UNAVAILABLE", Condition::Unavailable), "m"),
                503,
            ),
            (
                Error::new(&row("DEPLOYMENT_TIMEOUT", Condition::Timeout), "m"),
                503,
            ),
        ];
        for (error, status) in cases {
            assert_eq!(failure_status(&error), status, "{error}");
            assert!(status_description(status).is_some());
        }
        // the `408` of a body not complete in time is a server's option (ATIP-0038 2.1): no operation declares it, so a
        // derived OpenAPI document has no description of it
        let late = Error::core("INPUT_INVALID", "m").reason("BODY_TIMEOUT");
        assert_eq!(failure_status(&late), 408);
        assert!(status_description(408).is_none());
        assert_eq!(code_statuses("INPUT_INVALID", false, false), [400, 422]);
        assert_eq!(code_statuses("DEPLOYMENT_EXPIRED", false, true), [409, 410]);
        assert_eq!(code_statuses("DEPLOYMENT_EXPIRED", false, false), [409]);
        assert_eq!(code_statuses("LINT_FAILED", true, false), [422]);
        assert_eq!(code_statuses("RATE_LIMITED", false, false), [429]);
    }
}
