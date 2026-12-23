//! The short form of a long identifier (ATIP-0056): eight lower-case hexadecimal digits that text shows in its place, and
//! that an argument may accept. Nothing is stored: whoever has the identifier computes them.
//!
//! [`short_form`] is the form of one identifier, [`short_forms`] the forms of those one text shows, longer where two are
//! alike, and [`match_short`] what digits given as an argument name among the things the caller may see.

use crate::jcs::sha256_hex;

/// The algorithms whose name stands before a hash and is left out of its short form (ATIP-0056 1.2).
const ALGORITHMS: [&str; 4] = ["sha1:", "sha256:", "sha384:", "sha512:"];

/// A long identifier is longer than 16 characters (ATIP-0056 1.1); a shorter one has no short form.
fn is_long(identifier: &str) -> bool {
    identifier.chars().count() > 16
}

/// Every digit a short form of `identifier` can take, the first eight first: a hash's own, else those of its SHA-256.
fn digits_of(identifier: &str) -> String {
    let hash = ALGORITHMS
        .iter()
        .find_map(|algorithm| identifier.strip_prefix(algorithm))
        .unwrap_or(identifier);
    if hash.len() >= 40 && hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        hash.to_ascii_lowercase()
    } else {
        sha256_hex(identifier.as_bytes())
    }
}

/// The short form of `identifier` (ATIP-0056 1.2); one of at most 16 characters is returned as it is.
#[must_use]
pub fn short_form(identifier: &str) -> String {
    if !is_long(identifier) {
        return identifier.to_string();
    }
    let mut digits = digits_of(identifier);
    digits.truncate(8);
    digits
}

/// The short forms of the identifiers one text shows, in their order: where two are alike in eight digits, both have as
/// many more as tell them apart (ATIP-0056 1.3). One hash written with and without its algorithm is one identifier.
#[must_use]
pub fn short_forms<S: AsRef<str>>(identifiers: &[S]) -> Vec<String> {
    let digits: Vec<Option<String>> = identifiers
        .iter()
        .map(|identifier| {
            Some(identifier.as_ref())
                .filter(|id| is_long(id))
                .map(digits_of)
        })
        .collect();
    identifiers
        .iter()
        .zip(&digits)
        .map(|(identifier, own)| {
            let Some(own) = own else {
                return identifier.as_ref().to_string();
            };
            let mut length = 8;
            // one digest is one identifier: the same text again, or a hash with and without its algorithm
            for other in digits.iter().flatten().filter(|other| *other != own) {
                while length < own.len() && other.starts_with(&own[..length]) {
                    length += 1;
                }
            }
            own[..length].to_string()
        })
        .collect()
}

/// What [`match_short`] found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShortMatch<'a> {
    One(&'a str),
    None,
    /// More than one fits: for each, digits that tell it from the others (ATIP-0056 3.3).
    Many(Vec<String>),
}

/// The identifier among `candidates` that `value` names (ATIP-0056 3): the one equal to it, else the long one whose
/// digits begin with it, eight or more of them in either case. `candidates` are what the caller may see; a tool resolves
/// with this once the input is validated and before a key is reserved or a plan computed (3.2), refuses
/// [`ShortMatch::Many`] with `INPUT_INVALID`, reason `INVALID_VALUE` and these as `expected`, and answers
/// [`ShortMatch::None`] as it answers an unknown identifier.
#[must_use]
pub fn match_short<'a, S: AsRef<str>>(value: &str, candidates: &'a [S]) -> ShortMatch<'a> {
    let all = || candidates.iter().map(AsRef::as_ref);
    if let Some(whole) = all().find(|candidate| *candidate == value) {
        return ShortMatch::One(whole);
    }
    if value.len() < 8 || !value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return ShortMatch::None;
    }
    let given = value.to_ascii_lowercase();
    let mut found: Vec<(&str, String)> = Vec::new();
    for candidate in all().filter(|candidate| is_long(candidate)) {
        let digits = digits_of(candidate);
        if digits.starts_with(&given) && found.iter().all(|(seen, _)| *seen != candidate) {
            found.push((candidate, digits));
        }
    }
    match found.as_slice() {
        [] => ShortMatch::None,
        [(first, digits), rest @ ..] if rest.iter().all(|(_, other)| other == digits) => {
            ShortMatch::One(first)
        }
        _ => ShortMatch::Many(short_forms(
            &found
                .iter()
                .map(|(candidate, _)| *candidate)
                .collect::<Vec<_>>(),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::{match_short, short_form, short_forms, ShortMatch};

    const COMMIT: &str = "9aa983dacc19048d72431aefe9e3b965a2970fb8";
    const DIGEST: &str = "sha256:be4de02cd338c8db350f57add0c605f8fe90627c35ffc74c379c8b24e83b79ff";
    const ULID: &str = "01MAHRTKSYFPGMJBTW981AQCCK";
    const PREFIXED: &str = "ord_01a29dde-3b1c-7c44-9f0e-5d2b8a7c1e90";
    /// Alike `COMMIT` in the first eight digits and not in the ninth.
    const TWIN: &str = "9aa983da0c19048d72431aefe9e3b965a2970fb8";

    #[test]
    fn a_hash_shows_its_own_digits_and_any_other_long_identifier_those_of_its_sha_256() {
        let shown = [COMMIT, DIGEST, ULID, PREFIXED].map(short_form);
        assert_eq!(shown, ["9aa983da", "be4de02c", "5ad569a6", "c6edb0b7"]);
        assert_eq!(short_form("release-2026-12"), "release-2026-12");
        assert_eq!(short_form(&format!("sha256:{COMMIT}")), "9aa983da");
        assert_ne!(short_form(&format!("md5:{COMMIT}")), "9aa983da");
    }

    #[test]
    fn two_identifiers_alike_in_eight_digits_both_show_as_many_as_tell_them_apart() {
        assert_eq!(
            short_forms(&[COMMIT, TWIN, COMMIT, ULID]),
            ["9aa983dac", "9aa983da0", "9aa983dac", "5ad569a6"]
        );
    }

    #[test]
    fn digits_name_one_thing_several_or_none_and_the_whole_identifier_wins() {
        let all = [COMMIT, TWIN, ULID];
        assert_eq!(match_short("5AD569A6", &all), ShortMatch::One(ULID));
        assert_eq!(
            match_short("9aa983da", &all),
            ShortMatch::Many(vec!["9aa983dac".into(), "9aa983da0".into()])
        );
        assert_eq!(match_short("9aa983da0", &all), ShortMatch::One(TWIN));
        assert_eq!(match_short("5ad569a", &all), ShortMatch::None);
        assert_eq!(match_short("ffffffff", &all), ShortMatch::None);
        let prefixed = format!("sha1:{COMMIT}");
        assert_eq!(
            match_short("9aa983da", &[COMMIT, prefixed.as_str()]),
            ShortMatch::One(COMMIT)
        );
    }
}
