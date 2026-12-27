//! The condition a column sets on its own values, `@range` or the length of its text, as the
//! domain functions check it and as the tests pick values that meet it.

use rdra_ish_core::model::{Number, TypeDetail, ValueRange};

use super::ir::{FieldType, Scalar};

/// The largest `Int` every language holds without rounding (JavaScript's
/// `Number.MAX_SAFE_INTEGER`): where a sum on a column with an open range stops.
pub const LARGEST_INT: i64 = (1 << 53) - 1;

/// What a column takes beside null, which meets every limit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Limit {
    Range(Box<ValueRange>),
    /// The characters of a text; one bound at least is there.
    Length {
        min: Option<u32>,
        max: Option<u32>,
    },
}

impl Limit {
    pub fn of(range: Option<&ValueRange>, detail: TypeDetail) -> Option<Self> {
        match (range, detail.min_length, detail.length) {
            (Some(range), ..) => Some(Limit::Range(Box::new(range.clone()))),
            (None, None, None) => None,
            (None, min, max) => Some(Limit::Length { min, max }),
        }
    }

    /// What is in both limits. Two of different kinds are on columns of different types.
    pub fn and(&self, other: &Self) -> Self {
        match (self, other) {
            (Limit::Range(a), Limit::Range(b)) => Limit::Range(Box::new(a.and(b))),
            (Limit::Length { min, max }, Limit::Length { min: m, max: n }) => Limit::Length {
                min: (*min).max(*m),
                max: match (max, n) {
                    (Some(a), Some(b)) => Some(*a.min(b)),
                    (a, b) => a.or(*b),
                },
            },
            _ => self.clone(),
        }
    }

    /// Whether a column under it may hold a number below 0.
    pub fn takes_negatives(&self) -> bool {
        matches!(self, Limit::Range(range) if range.takes_negatives())
    }

    /// `from 1 to 100`, or `from 1 to 50 characters`.
    pub fn words(&self) -> String {
        match self {
            Limit::Range(range) => range.words(),
            Limit::Length { min, max } => TypeDetail {
                min_length: *min,
                length: *max,
                ..TypeDetail::default()
            }
            .length_words()
            .unwrap_or_else(|| "text".to_string()),
        }
    }

    /// Whether `text` is in the limit: a number of a range, or a text of the length.
    pub fn takes(&self, text: &str) -> bool {
        match self {
            Limit::Range(range) => Number::parse(text).is_some_and(|n| range.contains(&n)),
            Limit::Length { min, max } => {
                let count = text.chars().count();
                min.is_none_or(|min| count >= min as usize)
                    && max.is_none_or(|max| count <= max as usize)
            }
        }
    }

    /// `text`, the `k`-th sample of a value of type `ty`, or a value in the limit in its place:
    /// another for each `k` as long as the limit holds as many.
    pub fn fit(&self, ty: &FieldType, text: String, k: usize) -> String {
        match (self, ty) {
            (Limit::Range(range), FieldType::Scalar(s)) if s.is_number() => {
                if self.takes(&text) {
                    return text;
                }
                let step = i64::try_from(k).unwrap_or(0);
                let shifted = |by: Option<i64>| {
                    let bound = range.min.as_ref().or(range.max.as_ref())?.as_i64()?;
                    let n = bound.checked_add(by?)?;
                    (n.abs() <= LARGEST_INT).then(|| n.to_string())
                };
                [
                    shifted(Some(step)),
                    shifted(step.checked_neg()),
                    range.min.as_ref().map(Number::to_string),
                    range.max.as_ref().map(Number::to_string),
                ]
                .into_iter()
                .flatten()
                .find(|n| self.takes(n))
                .unwrap_or(text)
            }
            (Limit::Length { min, max }, FieldType::Scalar(Scalar::String)) => {
                let count = text.chars().count();
                let (min, max) = (min.map_or(0, |n| n as usize), max.map(|n| n as usize));
                // The end of a sample tells it from the others.
                let cut = max.map_or(0, |max| count.saturating_sub(max));
                let kept = text.chars().skip(cut);
                std::iter::repeat_n('x', min.saturating_sub(count))
                    .chain(kept)
                    .collect()
            }
            _ => text,
        }
    }

    /// The values of type `ty` just outside the limit, one for each end that has one: for calls
    /// it refuses.
    pub fn misses(&self, ty: &FieldType) -> Vec<String> {
        match (self, ty) {
            (Limit::Range(range), FieldType::Scalar(s)) if s.is_number() => {
                let outside = |bound: &Option<Number>, by: i64| {
                    let n = bound.as_ref()?.whole()?.checked_add(by)?;
                    let text = n.to_string();
                    (n.abs() <= LARGEST_INT && !self.takes(&text)).then_some(text)
                };
                let below = outside(&range.min, 0).or_else(|| outside(&range.min, -1));
                let above = outside(&range.max, 0).or_else(|| outside(&range.max, 1));
                below.into_iter().chain(above).collect()
            }
            // A text of a length no test should print is no miss, nor an empty one, which a line
            // of the traces cannot hold.
            (Limit::Length { min, max }, FieldType::Scalar(Scalar::String)) => {
                let short = min.and_then(|n| n.checked_sub(1)).filter(|n| *n > 0);
                let long = max.and_then(|n| n.checked_add(1));
                let texts = short.into_iter().chain(long).filter(|n| *n <= 1000);
                texts.map(|n| "x".repeat(n as usize)).collect()
            }
            _ => Vec::new(),
        }
    }

    /// The `Int`s of a range, each bound at an integer: a bound that is open, or past what an
    /// `Int` holds in every language, is where that ends.
    pub fn ints(&self) -> (i64, i64) {
        let Limit::Range(range) = self else {
            return (-LARGEST_INT, LARGEST_INT);
        };
        let bound = |n: &Option<Number>, open: i64| {
            let n = n.as_ref().and_then(Number::as_i64);
            n.map_or(open, |n| n.clamp(-LARGEST_INT, LARGEST_INT))
        };
        (
            bound(&range.min, -LARGEST_INT),
            bound(&range.max, LARGEST_INT),
        )
    }
}

/// The limit of the column a function writes, as its condition states it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ColumnLimit {
    pub entity: String,
    pub column: String,
    pub limit: Limit,
    /// The largest number of the range the model was checked with.
    pub checked: i64,
}

impl ColumnLimit {
    /// The `[code.ceilings]` key of the column: `Entity.column`.
    pub fn key(&self) -> String {
        format!("{}.{}", self.entity, self.column)
    }

    /// Lowers the end of the range to `n`, which `[code.ceilings]` sets; or why it cannot be.
    pub fn lower_to(&mut self, n: i64) -> Result<(), String> {
        let key = self.key();
        let Limit::Range(range) = &self.limit else {
            return Err(format!("\"{key}\" names a column that holds no number"));
        };
        if n < self.checked {
            return Err(format!(
                "\"{key}\" = {n} is below {}, the largest number of its {range} the model was checked at: the code would refuse values of {key} the model runs",
                self.checked
            ));
        }
        let lowered = range.and(&ValueRange {
            min: None,
            max: Some(Number::from(n)),
        });
        if lowered.is_empty() {
            return Err(format!("\"{key}\" = {n} leaves no number of its {range}"));
        }
        self.limit = Limit::Range(Box::new(lowered));
        Ok(())
    }

    /// The condition's name: `Range_Order_quantity` or `Length_Order_email`.
    pub fn id(&self) -> String {
        let kind = match self.limit {
            Limit::Range(_) => "Range",
            Limit::Length { .. } => "Length",
        };
        format!("{kind}_{}_{}", self.entity, self.column)
    }

    /// The condition in words: `Order.quantity is from 1 to 100`.
    pub fn label(&self) -> String {
        let verb = match self.limit {
            Limit::Range(_) => "is",
            Limit::Length { .. } => "has",
        };
        format!("{} {verb} {}", self.key(), self.limit.words())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn range(min: &str, max: &str) -> Limit {
        Limit::Range(Box::new(ValueRange {
            min: Number::parse(min),
            max: Number::parse(max),
        }))
    }

    const INT: FieldType = FieldType::Scalar(Scalar::Int);
    const TEXT: FieldType = FieldType::Scalar(Scalar::String);

    #[test]
    fn a_sample_is_in_the_limit() {
        let fit = |l: &Limit, k: usize| l.fit(&INT, k.to_string(), k);
        let samples = |l: Limit| [0, 1, 2].map(|k| fit(&l, k));
        assert_eq!(samples(range("1", "100")), ["1", "1", "2"]);
        assert_eq!(samples(range("100", "")), ["100", "101", "102"]);
        assert_eq!(samples(range("", "-5")), ["-5", "-6", "-7"]);
        assert_eq!(
            samples(range("9007199254740991", "")),
            ["9007199254740991"; 3]
        );
        assert_eq!(samples(range("0.01", "0.5")), ["0.01", "0.01", "0.01"]);
        let length = |min, max| Limit::Length { min, max };
        let text = |l: Limit, s: &str| l.fit(&TEXT, s.to_string(), 0);
        assert_eq!(text(length(Some(4), None), "s1"), "xxs1");
        assert_eq!(text(length(None, Some(2)), "s12"), "12");
        assert_eq!(text(length(Some(1), Some(50)), "s"), "s");
    }

    #[test]
    fn a_miss_is_outside_the_limit() {
        let misses = |l: Limit| l.misses(&INT);
        assert_eq!(misses(range("1", "100")), ["0", "101"]);
        assert_eq!(misses(range("1", "")), ["0"]);
        assert_eq!(misses(range("0.01", "")), ["0"]);
        assert_eq!(misses(range("-0.5", "2.5")), ["-1", "3"]);
        assert_eq!(misses(range("", "-2.5")), ["-2"]);
        assert!(misses(range("", "9007199254740991")).is_empty());
        let length = |min, max| Limit::Length { min, max }.misses(&TEXT);
        assert_eq!(length(Some(4), Some(5)), ["xxx", "xxxxxx"]);
        // An empty text is no value of a trace line.
        assert_eq!(length(Some(1), Some(3)), ["xxxx"]);
        assert!(length(Some(1), None).is_empty());
    }
}
