//! One part of a split of the operations (`--shard i/n`), for a deep run too long for one job.

use std::collections::BTreeSet;
use std::fmt;

use serde::{Serialize, Serializer};

/// The pattern of `--shard`: `i/n`, two positive integers. That `i` is at most `n` is judged by [`Shard::parse`].
pub const PATTERN: &str = "^[1-9][0-9]*/[1-9][0-9]*$";

/// Part `index` of `count`, from 1. The parts of one catalog hold every operation between them and no operation twice,
/// and which part holds an operation depends on the ids alone, not on the order a tool lists them in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shard {
    index: usize,
    count: usize,
}

impl Shard {
    /// The part `text` names; none when it is no `i/n` with 1 ≤ i ≤ n.
    pub fn parse(text: &str) -> Option<Self> {
        let number = |word: &str| {
            word.bytes()
                .all(|byte| byte.is_ascii_digit())
                .then(|| word.parse::<usize>().ok())
                .flatten()
        };
        let (index, count) = text.split_once('/')?;
        let (index, count) = (number(index)?, number(count)?);
        (1 <= index && index <= count).then_some(Self { index, count })
    }

    /// Keeps of `ids` those of this part: every `count`-th of them in id order, so the parts are of one size, give or
    /// take one.
    pub fn retain(self, ids: &mut Vec<String>) {
        let mut sorted: Vec<&str> = ids.iter().map(String::as_str).collect();
        sorted.sort_unstable();
        let mine: BTreeSet<String> = sorted
            .into_iter()
            .skip(self.index - 1)
            .step_by(self.count)
            .map(str::to_string)
            .collect();
        ids.retain(|id| mine.contains(id));
    }
}

impl fmt::Display for Shard {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.index, self.count)
    }
}

impl Serialize for Shard {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

#[cfg(test)]
mod tests {
    use super::Shard;

    #[test]
    fn the_parts_hold_every_operation_once_whatever_the_order() {
        let ids: Vec<String> = ["b.get", "a.list", "schema", "a.get", "c.delete"]
            .map(str::to_string)
            .to_vec();
        for count in 1..=ids.len() + 2 {
            let mut all = Vec::new();
            for index in 1..=count {
                let shard = Shard::parse(&format!("{index}/{count}")).expect("a part");
                let mut part = ids.clone();
                shard.retain(&mut part);
                assert!(part.len() <= ids.len().div_ceil(count), "{shard}");
                let mut reversed: Vec<String> = ids.iter().rev().cloned().collect();
                shard.retain(&mut reversed);
                reversed.reverse();
                assert_eq!(part, reversed, "{shard}");
                all.extend(part);
            }
            all.sort_unstable();
            let mut expected = ids.clone();
            expected.sort_unstable();
            assert_eq!(all, expected, "{count} parts");
        }
    }

    #[test]
    fn a_part_is_one_of_one_or_more() {
        for text in [
            "",
            "1",
            "0/3",
            "4/3",
            "1/0",
            "0/0",
            "a/b",
            "1/2/3",
            "+1/2",
            "1/-2",
            " 1/2",
            "1/99999999999999999999999999",
        ] {
            assert_eq!(Shard::parse(text), None, "{text:?}");
        }
        assert_eq!(
            Shard::parse("3/10").map(|shard| shard.to_string()),
            Some("3/10".to_string())
        );
    }
}
