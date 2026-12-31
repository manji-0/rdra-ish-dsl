//! `@range(1..100)`: the numbers a column or a DTO field holds.

use std::cmp::Ordering;
use std::fmt;

use super::TypeDetail;

/// A decimal number as a model writes one, of any size: two are equal when they are the same
/// number, however many zeros each was written with.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Number {
    negative: bool,
    /// Without leading zeros: empty for 0.
    whole: String,
    /// Without trailing zeros: empty for an integer.
    fraction: String,
}

impl Number {
    /// `-?[0-9]+(\.[0-9]+)?`, or `None`.
    pub fn parse(text: &str) -> Option<Self> {
        let digits = text.strip_prefix('-').unwrap_or(text);
        let (whole, fraction) = match digits.split_once('.') {
            Some((_, "")) => return None,
            Some(parts) => parts,
            None => (digits, ""),
        };
        let all_digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
        if whole.is_empty() || !all_digits(whole) || !all_digits(fraction) {
            return None;
        }
        let whole = whole.trim_start_matches('0').to_string();
        let fraction = fraction.trim_end_matches('0').to_string();
        Some(Number {
            // -0 is 0.
            negative: text.starts_with('-') && !(whole.is_empty() && fraction.is_empty()),
            whole,
            fraction,
        })
    }

    pub fn is_integer(&self) -> bool {
        self.fraction.is_empty()
    }

    /// This number with `scale` digits after the point, cut toward 0.
    fn cut(&self, scale: u32) -> Self {
        let digits = self.fraction.len().min(scale as usize);
        let sign = if self.negative { "-" } else { "" };
        let text = match &self.fraction[..digits] {
            "" => format!("{sign}0{}", self.whole),
            fraction => format!("{sign}0{}.{fraction}", self.whole),
        };
        Number::parse(&text).expect("the digits of a number")
    }

    /// The digits before the point, with the sign, when an `i64` holds them.
    pub fn whole(&self) -> Option<i64> {
        self.cut(0).as_i64()
    }

    /// The integer, when it is one that an `i64` holds.
    pub fn as_i64(&self) -> Option<i64> {
        self.is_integer().then(|| self.to_string().parse().ok())?
    }
}

impl From<i64> for Number {
    fn from(n: i64) -> Self {
        let whole = n.unsigned_abs().to_string();
        Number {
            negative: n < 0,
            whole: whole.trim_start_matches('0').to_string(),
            fraction: String::new(),
        }
    }
}

impl Ord for Number {
    fn cmp(&self, other: &Self) -> Ordering {
        // Without leading zeros the longer whole part is the larger one, and without trailing
        // zeros the fractions compare as text.
        let size = |a: &Self, b: &Self| {
            (a.whole.len(), &a.whole, &a.fraction).cmp(&(b.whole.len(), &b.whole, &b.fraction))
        };
        match (self.negative, other.negative) {
            (false, false) => size(self, other),
            (true, true) => size(other, self),
            (true, false) => Ordering::Less,
            (false, true) => Ordering::Greater,
        }
    }
}

impl PartialOrd for Number {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl fmt::Display for Number {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.negative {
            f.write_str("-")?;
        }
        f.write_str(if self.whole.is_empty() {
            "0"
        } else {
            &self.whole
        })?;
        if !self.fraction.is_empty() {
            write!(f, ".{}", self.fraction)?;
        }
        Ok(())
    }
}

/// The numbers from `min` to `max`, both included; a bound that is `None` is open. A null is in
/// no range and breaks none.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct ValueRange {
    pub min: Option<Number>,
    pub max: Option<Number>,
}

impl ValueRange {
    pub fn contains(&self, n: &Number) -> bool {
        self.min.as_ref().is_none_or(|min| min <= n) && self.max.as_ref().is_none_or(|max| n <= max)
    }

    /// Whether no number is in the range.
    pub fn is_empty(&self) -> bool {
        matches!((&self.min, &self.max), (Some(min), Some(max)) if min > max)
    }

    /// Whether some number of the range is one of `Decimal(p, s)`: the largest has `p` digits,
    /// `s` of them after the point.
    pub fn admits(&self, detail: TypeDetail) -> bool {
        let (Some(precision), Some(scale)) = (detail.precision, detail.scale) else {
            return !self.is_empty();
        };
        let nines = |n: u32| "9".repeat(n as usize);
        let whole = nines(precision.saturating_sub(scale));
        let largest = Number::parse(&format!("0{whole}.{}0", nines(scale)));
        let of_type = ValueRange {
            min: largest.clone().map(|n| Number {
                negative: true,
                ..n
            }),
            max: largest,
        };
        let held = self.and(&of_type);
        // Cut toward 0, a bound is still in the range or is on its far side; the range of the
        // type has both bounds, and one that spans 0 holds it.
        let bounds = [&held.min, &held.max].into_iter().flatten();
        held.contains(&Number::from(0)) || bounds.map(|n| n.cut(scale)).any(|n| held.contains(&n))
    }

    /// The integers from 0 up that the range holds, as the lowest and, where there is one, the
    /// highest: what `check` and `verify` keep the column in. `None` where none is one of
    /// `numbers`, those they explore.
    pub fn explored(&self, numbers: impl IntoIterator<Item = i64>) -> Option<(i64, Option<i64>)> {
        let zero = Number::from(0);
        let lowest = self.lowest()?;
        let highest = match &self.max {
            Some(max) if *max < zero => return None,
            // TLC reads no number past 32 bits, and a run holds none.
            Some(max) => max.whole().filter(|n| *n <= i64::from(i32::MAX)),
            None => None,
        };
        let holds = |n: i64| lowest <= n && highest.is_none_or(|max| n <= max);
        (numbers.into_iter().any(holds)).then_some((lowest, highest))
    }

    /// The lowest integer from 0 up that the lower bound admits, when an `i64` holds it.
    pub fn lowest(&self) -> Option<i64> {
        match &self.min {
            Some(min) if *min > Number::from(0) => {
                min.whole()?.checked_add(i64::from(!min.is_integer()))
            }
            _ => Some(0),
        }
    }

    /// Whether the range holds a number below 0, which `check` and `verify` do not explore.
    pub fn takes_negatives(&self) -> bool {
        self.min.as_ref().is_none_or(|min| min.negative)
    }

    /// Whether a bound among the numbers `0..=int_max` is no integer, so that `explored` leaves
    /// out the fractions between it and the next one: `0.5` of `0.01..*`.
    pub fn cuts_fractions(&self, int_max: u8) -> bool {
        let (zero, top) = (Number::from(0), Number::from(i64::from(int_max)));
        let mut bounds = [&self.min, &self.max].into_iter().flatten();
        bounds.any(|n| !n.is_integer() && *n > zero && *n < top)
    }

    /// The first integer above 0 in the range: where the ids of new rows start.
    pub fn first_positive(&self) -> Option<i64> {
        let first = match &self.min {
            Some(min) if *min > Number::from(1) => min.as_i64()?,
            _ => 1,
        };
        self.contains(&Number::from(first)).then_some(first)
    }

    /// The numbers in both ranges.
    pub fn and(&self, other: &Self) -> Self {
        ValueRange {
            min: self.min.clone().max(other.min.clone()),
            max: match (&self.max, &other.max) {
                (Some(a), Some(b)) => Some(a.min(b).clone()),
                (a, b) => a.clone().or_else(|| b.clone()),
            },
        }
    }

    /// `from 1 to 100`, `at least 1` or `at most 100`.
    pub fn words(&self) -> String {
        match (&self.min, &self.max) {
            (Some(min), Some(max)) => format!("from {min} to {max}"),
            (Some(min), None) => format!("at least {min}"),
            (None, Some(max)) => format!("at most {max}"),
            (None, None) => "any number".to_string(),
        }
    }
}

/// `@range(1..100)`, as the model writes it.
impl fmt::Display for ValueRange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = |bound: &Option<Number>| bound.as_ref().map(Number::to_string);
        f.write_str(&rdra_ish_syntax::format::format_range(
            text(&self.min).as_deref(),
            text(&self.max).as_deref(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(text: &str) -> Number {
        Number::parse(text).unwrap()
    }

    #[test]
    fn numbers_order_by_value() {
        let ordered = [
            "-10", "-9.5", "-9.05", "-0.1", "0", "0.09", "0.1", "0.11", "2", "10", "10.01",
        ];
        for (i, a) in ordered.iter().enumerate() {
            for (j, b) in ordered.iter().enumerate() {
                assert_eq!(n(a).cmp(&n(b)), i.cmp(&j), "{a} {b}");
            }
        }
        assert_eq!(n("-0.00"), n("0"));
        assert_eq!(n("007.50"), n("7.5"));
        assert_eq!(n("007.50").to_string(), "7.5");
        assert_eq!(n("-12").as_i64(), Some(-12));
        assert_eq!(Number::from(-12), n("-12"));
        assert_eq!(Number::from(0), n("0"));
        assert_eq!(n("1.5").as_i64(), None);
        for bad in ["", "-", ".5", "5.", "1e3", "+1", "1.2.3", "--1"] {
            assert_eq!(Number::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_range_holds_its_bounds() {
        let range = |min: Option<&str>, max: Option<&str>| ValueRange {
            min: min.map(n),
            max: max.map(n),
        };
        let one_to_ten = range(Some("1"), Some("10"));
        assert!(one_to_ten.contains(&n("1.0")) && one_to_ten.contains(&n("10")));
        assert!(!one_to_ten.contains(&n("0.99")) && !one_to_ten.contains(&n("10.01")));
        assert_eq!(
            one_to_ten.and(&range(None, Some("5"))),
            range(Some("1"), Some("5"))
        );
        assert_eq!(range(None, None).and(&one_to_ten), one_to_ten);
        assert!(one_to_ten.and(&range(Some("11"), None)).is_empty());
        assert_eq!(range(Some("-1"), None).to_string(), "@range(-1..*)");
        assert_eq!(range(Some("-1"), None).first_positive(), Some(1));
        assert_eq!(range(Some("100"), None).first_positive(), Some(100));
        assert_eq!(range(None, Some("0")).first_positive(), None);
    }

    #[test]
    fn a_run_explores_the_integers_of_a_range() {
        for (min, max, held) in [
            (Some("1"), Some("3"), Some((1, Some(3)))),
            (Some("-5"), Some("5"), Some((0, Some(5)))),
            (None, Some("100"), Some((0, Some(100)))),
            (Some("0.01"), None, Some((1, None))),
            (Some("0.5"), Some("2.5"), Some((1, Some(2)))),
            (Some("0.1"), Some("0.9"), None),
            (Some("6"), None, None),
            (None, Some("-1"), None),
            (None, Some("255"), Some((0, Some(255)))),
            (None, Some("256"), Some((0, Some(256)))),
            (None, Some("2147483648"), Some((0, None))),
            (None, Some("99999999999999999999"), Some((0, None))),
        ] {
            let range = ValueRange {
                min: min.map(n),
                max: max.map(n),
            };
            assert_eq!(range.explored(0..=5), held, "{range}");
        }
    }

    #[test]
    fn a_fraction_bound_among_the_explored_numbers_cuts_some_off() {
        for (min, max, cuts) in [
            (Some("0.01"), None, true),
            (Some("0"), Some("2.5"), true),
            (Some("0"), Some("99.99"), false),
            (Some("-0.5"), Some("5"), false),
            (Some("1"), Some("3"), false),
        ] {
            let range = ValueRange {
                min: min.map(n),
                max: max.map(n),
            };
            assert_eq!(range.cuts_fractions(5), cuts, "{range}");
        }
    }

    #[test]
    fn a_range_admits_the_numbers_of_a_type() {
        let decimal = |precision, scale| TypeDetail {
            precision: Some(precision),
            scale: Some(scale),
            ..TypeDetail::default()
        };
        for (min, max, detail, held) in [
            (Some("100"), None, decimal(3, 2), false),
            (Some("9.99"), None, decimal(3, 2), true),
            (Some("9.991"), None, decimal(3, 2), false),
            (None, Some("-10"), decimal(3, 2), false),
            (None, Some("-9.99"), decimal(3, 2), true),
            (Some("0.001"), Some("0.009"), decimal(3, 2), false),
            (Some("0.001"), Some("0.01"), decimal(3, 2), true),
            (Some("-0.019"), Some("-0.011"), decimal(3, 2), false),
            (Some("-0.01"), Some("-0.001"), decimal(3, 2), true),
            (Some("-0.001"), Some("0.001"), decimal(3, 2), true),
            (Some("1000"), None, decimal(3, 0), false),
            (Some("999"), None, decimal(3, 0), true),
            (Some("0.5"), None, decimal(2, 2), true),
            (Some("1"), None, decimal(2, 2), false),
            (Some("1000"), None, TypeDetail::default(), true),
        ] {
            let range = ValueRange {
                min: min.map(n),
                max: max.map(n),
            };
            assert_eq!(range.admits(detail), held, "{range} {detail:?}");
        }
    }
}
