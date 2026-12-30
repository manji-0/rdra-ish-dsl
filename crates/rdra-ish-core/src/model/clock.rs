//! Lengths of time, and the marks of the model's clock that stand for them.

use std::collections::BTreeSet;

use rdra_ish_syntax::ast::{DurationLit, TimeUnit};

use super::ColumnType;

/// A length of time a step adds to a date, or takes from it: `days(14)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Duration {
    /// How many of the unit: from 1, and at most [`Duration::MOST_MINUTES`] in all.
    count: u32,
    unit: TimeUnit,
    /// `- days(14)`.
    minus: bool,
}

impl Duration {
    /// About 1,000 years. The generated code works in years of four digits.
    pub const MOST_MINUTES: i64 = 365_000 * 24 * 60;

    /// `None` for a length of 0 or past [`Duration::MOST_MINUTES`].
    pub fn new(count: i64, unit: TimeUnit, minus: bool) -> Option<Self> {
        let minutes = count.checked_mul(unit.minutes())?;
        if !(1..=Self::MOST_MINUTES).contains(&minutes) {
            return None;
        }
        Some(Duration {
            count: u32::try_from(count).ok()?,
            unit,
            minus,
        })
    }

    /// The length `lit` spells, to add to a date of type `to` or (`minus`) to take away; `Err` with
    /// why there is none, or with nothing for a unit that the parser has reported.
    pub fn read(lit: &DurationLit, minus: bool, to: &ColumnType) -> Result<Self, Option<String>> {
        let unit = lit.unit().ok_or(None)?;
        let count = lit.count.parse().unwrap_or(i64::MAX);
        let shift = Duration::new(count, unit, minus).ok_or_else(|| {
            let most = Self::MOST_MINUTES / unit.minutes();
            let (unit, count) = (unit.as_str(), &lit.count);
            format!("`{unit}({count})` is not from 1 to {most} {unit}")
        })?;
        if *to == ColumnType::Date && unit != TimeUnit::Days {
            let reason = "the column is a `Date`, which holds no time of day: write `days(n)`, or make it a `DateTime`";
            return Err(Some(reason.to_string()));
        }
        Ok(shift)
    }

    pub fn count(&self) -> u32 {
        self.count
    }

    pub fn unit(&self) -> TimeUnit {
        self.unit
    }

    pub fn minus(&self) -> bool {
        self.minus
    }

    /// Its length in minutes, whatever its sign.
    pub fn minutes(&self) -> i64 {
        i64::from(self.count) * self.unit.minutes()
    }

    /// The minutes it adds to a date, below 0 where it takes them away.
    pub fn signed_minutes(&self) -> i64 {
        match self.minus {
            true => -self.minutes(),
            false => self.minutes(),
        }
    }

    /// `days(14)`.
    pub fn text(&self) -> String {
        format!("{}({})", self.unit.as_str(), self.count)
    }

    /// As the right-hand side writes it after the date: ` + days(14)`.
    pub fn offset_text(&self) -> String {
        format!(" {} {}", if self.minus { '-' } else { '+' }, self.text())
    }
}

/// `minutes` in the longest unit that holds it whole: `14 days`, `1 hour`.
pub fn minutes_text(minutes: i64) -> String {
    let unit = [TimeUnit::Days, TimeUnit::Hours, TimeUnit::Minutes]
        .into_iter()
        .find(|unit| minutes % unit.minutes() == 0)
        .unwrap_or(TimeUnit::Minutes);
    let count = minutes / unit.minutes();
    let name = unit.as_str();
    match count {
        1 => format!("1 {}", name.trim_end_matches('s')),
        n => format!("{n} {name}"),
    }
}

/// How the model's lengths of time become marks of its clock, which `now` ticks through one by
/// one. It reads the model alone and no bound, so a verdict at a wider Int range is of the same
/// marks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClockMarks {
    /// The lengths the model gives a date that something reads, in minutes, the shortest first.
    lengths: Vec<i64>,
    /// The length of one mark, in minutes, where the marks keep the ratio of the lengths:
    /// their greatest common divisor. `None` where they keep the order alone.
    mark: Option<i64>,
}

impl ClockMarks {
    /// The most marks a length takes where the marks keep the ratios: the clock ends at 5 by
    /// default, and a deadline passes one mark after it comes.
    pub const MOST_EXACT: i64 = 4;

    /// The marks of `lengths`, in minutes; `None` for none.
    pub(crate) fn of(lengths: BTreeSet<i64>) -> Option<Self> {
        let longest = *lengths.last()?;
        let gcd = lengths.iter().fold(0, |a, b| gcd(a, *b));
        Some(ClockMarks {
            mark: (longest / gcd <= Self::MOST_EXACT).then_some(gcd),
            lengths: lengths.into_iter().collect(),
        })
    }

    /// The marks `length` takes, 1 or more.
    fn marks(&self, minutes: i64) -> i64 {
        match self.mark {
            Some(mark) => minutes / mark,
            None => {
                let at = self.lengths.partition_point(|l| *l < minutes);
                i64::try_from(at).map_or(i64::MAX, |at| at.saturating_add(1))
            }
        }
    }

    /// What `d` adds to a date, in marks: below 0 for one that is taken away.
    pub fn of_duration(&self, d: &Duration) -> i64 {
        let marks = self.marks(d.minutes());
        if d.minus {
            -marks
        } else {
            marks
        }
    }

    /// The length of one mark in minutes; `None` where the marks keep only the order.
    pub fn exact(&self) -> Option<i64> {
        self.mark
    }

    /// Each length in minutes with its marks, the shortest first.
    pub fn table(&self) -> impl Iterator<Item = (i64, i64)> + '_ {
        self.lengths.iter().map(|l| (*l, self.marks(*l)))
    }

    /// The marks of the longest length.
    pub fn longest(&self) -> i64 {
        self.table().map(|(_, marks)| marks).max().unwrap_or(0)
    }

    /// The mapping in one line: `1 mark = 30 days; 60 days = 2 marks, 90 days = 3 marks`.
    pub fn text(&self) -> String {
        let marks = |n: i64| format!("{n} mark{}", if n == 1 { "" } else { "s" });
        let each: Vec<String> = self
            .table()
            .map(|(l, n)| format!("{} = {}", minutes_text(l), marks(n)))
            .collect();
        match self.mark {
            Some(_) => each.join(", "),
            None => format!(
                "{} (the order of the lengths, not their ratio)",
                each.join(", ")
            ),
        }
    }
}

fn gcd(a: i64, b: i64) -> i64 {
    if b == 0 {
        a
    } else {
        gcd(b, a % b)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn marks(days: &[i64]) -> (Option<i64>, Vec<i64>) {
        let marks = ClockMarks::of(days.iter().map(|d| d * 24 * 60).collect()).unwrap();
        let of = days.iter().map(|d| marks.marks(d * 24 * 60)).collect();
        (marks.exact().map(|m| m / (24 * 60)), of)
    }

    #[test]
    fn lengths_keep_their_ratio_up_to_four_marks() {
        assert_eq!(marks(&[14]), (Some(14), vec![1]));
        assert_eq!(marks(&[90, 60]), (Some(30), vec![3, 2]));
        assert_eq!(marks(&[7, 28]), (Some(7), vec![1, 4]));
        assert_eq!(marks(&[30, 60, 90, 120, 180]), (None, vec![1, 2, 3, 4, 5]));
    }

    #[test]
    fn lengths_of_different_units_keep_their_order() {
        let d = |n, unit| Duration::new(n, unit, false).unwrap();
        let (short, long) = (d(10, TimeUnit::Minutes), d(30, TimeUnit::Days));
        let marks = ClockMarks::of([short, long].iter().map(Duration::minutes).collect()).unwrap();
        assert_eq!(
            (marks.of_duration(&short), marks.of_duration(&long)),
            (1, 2)
        );
        assert_eq!(
            marks.text(),
            "10 minutes = 1 mark, 30 days = 2 marks (the order of the lengths, not their ratio)"
        );
        let back = Duration::new(720, TimeUnit::Hours, true).unwrap();
        assert_eq!(marks.of_duration(&back), -2, "30 days, taken away");
    }

    #[test]
    fn a_length_is_from_one_minute_to_a_thousand_years() {
        for (count, unit) in [
            (0, TimeUnit::Days),
            (-1, TimeUnit::Days),
            (365_001, TimeUnit::Days),
            (i64::MAX, TimeUnit::Days),
        ] {
            assert_eq!(Duration::new(count, unit, false), None, "{count}");
        }
        assert!(Duration::new(365_000, TimeUnit::Days, false).is_some());
        assert_eq!(minutes_text(60), "1 hour");
        assert_eq!(minutes_text(1500), "25 hours");
    }
}
