//! What an anchor that names nothing, or several paths, could be written
//! as instead ([`Spellings`]), and the two causes that name them: the
//! paths of an ambiguous symbol ([`Ambiguity`]), and the anchors on
//! headers the index reads that declare a symbol no resolver reads
//! ([`Declarations`]).

use std::collections::BTreeSet;
use std::fmt;

/// The spellings a cause names at most; the rest are counted, so a cause
/// stays a sentence whatever the file holds.
const MAX_SPELLINGS: usize = 5;

/// Symbols or anchors, each as an anchor writes it, in order: the first
/// [`MAX_SPELLINGS`] and the count of the rest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Spellings {
    listed: Vec<String>,
    more: usize,
}

impl Spellings {
    pub(super) fn of(all: BTreeSet<String>) -> Self {
        let more = all.len().saturating_sub(MAX_SPELLINGS);
        Self {
            listed: all.into_iter().take(MAX_SPELLINGS).collect(),
            more,
        }
    }

    /// How many there are, those left out included.
    const fn count(&self) -> usize {
        self.listed.len() + self.more
    }
}

/// Each in backticks, the last after `and`: `` `a`, `b` and `c` ``, or
/// `` `a` and 3 more `` past [`MAX_SPELLINGS`].
impl fmt::Display for Spellings {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let last = match self.more {
            0 => self.listed.len().saturating_sub(1),
            _ => self.listed.len(),
        };
        for (at, spelling) in self.listed.iter().enumerate() {
            match at {
                0 => {}
                at if at == last => f.write_str(" and ")?,
                _ => f.write_str(", ")?,
            }
            write!(f, "`{spelling}`")?;
        }
        match self.more {
            0 => Ok(()),
            more => write!(f, " and {more} more"),
        }
    }
}

/// The paths an ambiguous symbol names, two or more, each spelled as a
/// symbol: a fuller spelling of one of them tells it apart.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Ambiguity(pub(super) Spellings);

#[cfg(test)]
impl Ambiguity {
    /// The ambiguity of `paths`, each spelled as a symbol.
    pub(crate) fn of(paths: &[&str]) -> Self {
        Self(Spellings::of(
            paths.iter().map(|&path| path.to_owned()).collect(),
        ))
    }
}

impl fmt::Display for Ambiguity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let paths = &self.0;
        let count = paths.count();
        write!(f, "its symbol names definitions of {count} paths, {paths}")
    }
}

/// The anchors, on walked headers the index reads, whose file declares a
/// symbol's whole path, where the symbol is on a file no resolver reads:
/// the anchors that name its declaration instead. Empty where no header
/// declares it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Declarations(pub(super) Spellings);

#[cfg(test)]
impl Declarations {
    /// No header declares the symbol.
    pub(crate) fn none() -> Self {
        Self(Spellings::of(BTreeSet::new()))
    }
}

/// What follows the cause: nothing where no header declares the symbol,
/// else the anchors that name its declaration.
impl fmt::Display for Declarations {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let anchors = &self.0;
        match anchors.count() {
            0 => Ok(()),
            1 => write!(
                f,
                "; the anchor {anchors} names its declaration in a header the index reads"
            ),
            _ => write!(
                f,
                "; the anchors {anchors} name its declarations in headers the index reads"
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spellings(count: usize) -> Spellings {
        Spellings::of((0..count).map(|at| format!("s{at}")).collect())
    }

    /// One, two and three spellings are listed whole, the last after
    /// `and`; past the bound the rest are counted after the last listed.
    #[test]
    fn spellings_list_the_first_five_and_count_the_rest() {
        let shown: Vec<String> = [1, 2, 3, 5, 8].map(|n| spellings(n).to_string()).into();

        assert_eq!(
            shown,
            [
                "`s0`",
                "`s0` and `s1`",
                "`s0`, `s1` and `s2`",
                "`s0`, `s1`, `s2`, `s3` and `s4`",
                "`s0`, `s1`, `s2`, `s3`, `s4` and 3 more",
            ]
        );
        assert_eq!(spellings(8).count(), 8);
    }
}
