//! What the requests of the HTTP check cannot show, for the coverage of its cases.

use std::collections::BTreeMap;

/// A kind of mistake that a handler may make and still pass, or of request that is not sent, in the
/// order the coverage tells them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Gap {
    /// Fields that nothing ties to what the use case takes.
    Omitted,
    /// APIs whose every call is refused.
    NeverRun,
    /// Rows that have no other of their entity beside them.
    Alone,
    /// Fields with one value in every call that runs.
    Constant,
    /// Lists, with what of their read the rows do not show.
    Untold,
    /// Pairs of fields with one value in both.
    Swapped,
    /// APIs whose list has one item in every call that runs.
    OneItem,
    /// APIs whose use case can create several rows, and whose request has no list.
    OneRow,
    /// Pairs of fields of an item with one value in both, after the first item.
    SwappedFurther,
    /// APIs that have no refused item after the first.
    NoneRefused,
    /// APIs whose items would share a value of a unique rule.
    Shared,
    /// APIs that have no two equal items.
    NoneEqual,
    /// Fields with the value of the first item in every other.
    UnlikeFirst,
    /// Fields of a response that nothing ties to a row.
    Unsaid,
    /// APIs with no response in the model.
    Silent,
    /// APIs that are not tried without a caller.
    NoAuth,
}

impl Gap {
    fn says(self) -> &'static str {
        match self {
            Gap::Omitted => {
                "never sent, since no maps_field ties it to a column the use case takes"
            }
            Gap::NeverRun => "only refused calls, so a handler that refuses each passes",
            Gap::Alone => "one row in every call that runs, so a handler that takes any passes",
            Gap::Constant => {
                "one value in every call that runs, so a handler that ignores it passes"
            }
            Gap::Untold => {
                "not told by the rows of a list, so a handler that leaves it out passes"
            }
            Gap::Swapped => {
                "the same value in both in every call that runs, so a handler that swaps them passes"
            }
            Gap::OneItem => {
                "one item in the list of every call that runs, so a handler that takes the first alone passes"
            }
            Gap::OneRow => {
                "one row of the several that the use case can create, since the request has no list for them"
            }
            Gap::SwappedFurther => {
                "the same value in both in every item of a list after its first, so a handler that swaps them there passes"
            }
            Gap::NoneRefused => {
                "no item of a list after its first is refused, so a handler that leaves such an item out passes"
            }
            Gap::Shared => {
                "no two items of a list share a value that has to be unique, since the database alone refuses them, so a handler that leaves one out passes"
            }
            Gap::NoneEqual => {
                "no two items of a list are equal, so a handler that keeps one of them passes"
            }
            Gap::UnlikeFirst => {
                "the same value in each item of a list, so a handler that takes the first one's for all passes"
            }
            Gap::Unsaid => {
                "not compared in the body, since no maps_field ties it to a column of its type in the one row of its entity in the call"
            }
            Gap::Silent => "no body compared, since the model has no response for it",
            Gap::NoAuth => {
                "not tried without a caller, since the model has no `auth` or no actor for it, or each call needs the clock"
            }
        }
    }
}

/// The APIs, fields and rows that each kind is about, in the order they were found.
#[derive(Debug, Default)]
pub(super) struct Gaps(BTreeMap<Gap, Vec<String>>);

impl Gaps {
    pub fn add(&mut self, gap: Gap, of: impl Into<String>) {
        self.0.entry(gap).or_default().push(of.into());
    }

    pub fn extend(&mut self, gap: Gap, of: impl IntoIterator<Item = String>) {
        of.into_iter().for_each(|of| self.add(gap, of));
    }

    pub fn has(&self, gap: Gap, of: &str) -> bool {
        self.0
            .get(&gap)
            .is_some_and(|all| all.iter().any(|o| o == of))
    }

    /// A line for each kind there is.
    pub fn lines(mut self) -> Vec<String> {
        // Two APIs may answer with one DTO.
        if let Some(unsaid) = self.0.get_mut(&Gap::Unsaid) {
            unsaid.sort();
            unsaid.dedup();
        }
        let line = |(gap, of): (&Gap, &Vec<String>)| format!("{}: {}", gap.says(), of.join(", "));
        self.0.iter().map(line).collect()
    }
}
