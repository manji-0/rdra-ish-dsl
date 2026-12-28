//! The condition a column sets on its own values, `@range`, or the length and the `@format`
//! of its text, as the domain functions check it and as the tests pick values that meet it.

use rdra_ish_core::model::{ModelColumn, Number, TextFormat, TypeDetail, ValueRange, ULID_LENGTH};

use super::ir::{FieldType, Scalar};

/// The largest `Int` every language holds without rounding (JavaScript's
/// `Number.MAX_SAFE_INTEGER`): where a sum on a column with an open range stops.
pub const LARGEST_INT: i64 = (1 << 53) - 1;

/// What a column takes beside null, which meets every limit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Limit {
    Range(Box<ValueRange>),
    /// The characters of a text, `min` being 0 where any few do, and what it spells; it asks for
    /// one of the three at least.
    Text {
        min: u32,
        max: Option<u32>,
        format: Option<TextFormat>,
    },
}

impl Limit {
    pub fn of(column: &ModelColumn) -> Option<Self> {
        if let Some(range) = &column.range {
            return Some(Limit::Range(Box::new(range.clone())));
        }
        let (min, max, format) = (
            column.detail.min_length.unwrap_or(0),
            column.detail.length,
            column.format,
        );
        (min > 0 || max.is_some() || format.is_some()).then_some(Limit::Text { min, max, format })
    }

    /// The conditions it stands for, each one a function names on its own: a range, a length, or
    /// a format.
    pub fn parts(&self) -> Vec<Self> {
        let Limit::Text { min, max, format } = *self else {
            return vec![self.clone()];
        };
        let length = (min > 0 || max.is_some()).then_some(Limit::Text {
            min,
            max,
            format: None,
        });
        let format = format.map(|format| Limit::Text {
            min: 0,
            max: None,
            format: Some(format),
        });
        length.into_iter().chain(format).collect()
    }

    /// What is in both limits. Two of different kinds are on columns of different types.
    pub fn and(&self, other: &Self) -> Self {
        match (self, other) {
            (Limit::Range(a), Limit::Range(b)) => Limit::Range(Box::new(a.and(b))),
            (
                Limit::Text { min, max, format },
                Limit::Text {
                    min: m,
                    max: n,
                    format: f,
                },
            ) => Limit::Text {
                min: (*min).max(*m),
                max: match (max, n) {
                    (Some(a), Some(b)) => Some(*a.min(b)),
                    (a, b) => a.or(*b),
                },
                format: match (*format, *f) {
                    // Of two that no text has, one is enough to refuse it.
                    (Some(a), Some(b)) => Some(a.and(b).unwrap_or(a)),
                    (a, b) => a.or(b),
                },
            },
            _ => self.clone(),
        }
    }

    /// One of [`Self::parts`], with what `all` asks of a text beside it, so that a miss of the one
    /// condition meets the others: a length keeps its own ends and takes the format, and a format
    /// takes the length.
    pub fn within(&self, all: &Self) -> Self {
        match (self, all) {
            (Limit::Text { format: None, .. }, Limit::Text { format, .. }) => {
                self.and(&Limit::Text {
                    min: 0,
                    max: None,
                    format: *format,
                })
            }
            (Limit::Text { .. }, _) => self.and(all),
            (Limit::Range(_), _) => self.clone(),
        }
    }

    /// Whether a column under it may hold a number below 0.
    pub fn takes_negatives(&self) -> bool {
        matches!(self, Limit::Range(range) if range.takes_negatives())
    }

    /// `from 1 to 100`, `from 1 to 50 characters` or `an email address`.
    pub fn words(&self) -> String {
        match self {
            Limit::Range(range) => range.words(),
            Limit::Text { min, max, format } => {
                let detail = TypeDetail {
                    min_length: Some(*min).filter(|min| *min > 0),
                    length: *max,
                    ..TypeDetail::default()
                };
                (format.map(|format| format.words().to_string()).into_iter())
                    .chain(detail.length_words())
                    .collect::<Vec<_>>()
                    .join(" of ")
            }
        }
    }

    /// Whether `text` is in the limit: a number of a range, or a text of the length
    /// and the format.
    pub fn takes(&self, text: &str) -> bool {
        match self {
            Limit::Range(range) => Number::parse(text).is_some_and(|n| range.contains(&n)),
            Limit::Text { min, max, format } => {
                let count = text.chars().count();
                format.is_none_or(|format| format.takes(text))
                    && count >= *min as usize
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
            (
                Limit::Text {
                    min,
                    max,
                    format: Some(TextFormat::Email),
                },
                FieldType::Scalar(Scalar::String),
            ) => {
                let domain = email_domain(max.map(|n| n as usize), text.chars().count());
                let end = u32::try_from(domain.len()).unwrap_or(0);
                let local = |c: &char| TextFormat::Email.takes(&format!("{c}@b"));
                let kept: String = text.chars().filter(local).collect();
                let of_length = Limit::Text {
                    min: min.saturating_sub(end).max(1),
                    max: max.map(|max| max.saturating_sub(end)),
                    format: None,
                };
                of_length.fit(ty, kept, k) + domain
            }
            (
                Limit::Text {
                    min,
                    max,
                    format: Some(format),
                },
                FieldType::Scalar(Scalar::String),
            ) => sample(*format, &text, *min as usize, max.map(|n| n as usize)),
            (Limit::Text { min, max, .. }, FieldType::Scalar(Scalar::String)) => {
                let count = text.chars().count();
                let (min, max) = (*min as usize, max.map(|n| n as usize));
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

    /// The number `text`, or one in the limit in its place where a column rounds it to `scale`
    /// digits after the point, as it does an end of the range like `0.0005`: another for each `k`
    /// as long as the limit holds as many.
    pub fn to_scale(&self, text: String, scale: u32, k: usize) -> String {
        let (whole, fraction) = text.split_once('.').unwrap_or((&text, ""));
        let digits = scale as usize;
        let Some((kept, cut)) = fraction.split_at_checked(digits) else {
            return text;
        };
        if cut.trim_end_matches('0').is_empty() {
            return text;
        }
        let Ok(units) = format!("{whole}{kept}").parse::<i128>() else {
            return text;
        };
        let of = |units: i128| {
            let sign = if units < 0 { "-" } else { "" };
            let all = format!("{:0width$}", units.unsigned_abs(), width = digits + 1);
            let (whole, fraction) = all.split_at(all.len() - digits);
            let point = if digits == 0 { "" } else { "." };
            format!("{sign}{whole}{point}{fraction}")
        };
        let takes = |units: &i128| self.takes(&of(*units));
        let step = i128::try_from(k).unwrap_or(0);
        let Some(first) = [units, units + 1, units - 1].into_iter().find(takes) else {
            return text;
        };
        let others = [first + step, first - step];
        of(others.into_iter().find(takes).unwrap_or(first))
    }

    /// The values of type `ty` just outside the limit, one for each end that has one, and for a
    /// format two of the right length that it refuses: for calls it refuses.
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
            (Limit::Text { min, max, format }, FieldType::Scalar(Scalar::String)) => {
                let printed = |n: &u32| (1..=1000).contains(n);
                let short = min.checked_sub(1);
                let long = max.and_then(|n| n.checked_add(1));
                let of_length = |n: u32| {
                    let format = *format;
                    let exact = Limit::Text {
                        min: n,
                        max: Some(n),
                        format,
                    };
                    let text = exact.fit(ty, "x".to_string(), 0);
                    // No text so short has the format.
                    match exact.takes(&text) {
                        true => text,
                        false => "x".repeat(n as usize),
                    }
                };
                let unlike = |end: &str| {
                    let text = "x".repeat((*min as usize).saturating_sub(end.len()).max(1)) + end;
                    let fits = text.len() <= max.map_or(1000, |max| max.min(1000) as usize);
                    fits.then_some(text)
                };
                let unlike = format.map(|format| match format {
                    TextFormat::Email => ["", "@"].map(unlike),
                    _ => near_misses(format, &self.fit(ty, "x".to_string(), 0))
                        .map(|text| Some(text).filter(|text| text.len() <= 1000)),
                });
                (short.into_iter().chain(long).filter(printed))
                    .map(of_length)
                    .chain(unlike.into_iter().flatten().flatten())
                    .collect()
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

/// `text` as a value of `format` from `min` to `max` characters long, which `admits` says there
/// is one of: another for another end of `text`, and in the order of the texts for those of one
/// length and case.
fn sample(format: TextFormat, text: &str, min: usize, max: Option<usize>) -> String {
    let last = |text: &str, n: usize| -> String {
        let cut = text.chars().count().saturating_sub(n);
        text.chars().skip(cut).collect()
    };
    match format {
        TextFormat::Email => text.to_string(),
        // The bytes in the digits that say neither version nor variant.
        TextFormat::Uuid | TextFormat::Guid => {
            let bytes = text.as_bytes();
            let kept = &bytes[bytes.len().saturating_sub(12)..];
            let hex: String = kept.iter().map(|b| format!("{b:02x}")).collect();
            let hex = format!("{hex:0>24}");
            format!("{}-{}-4000-8000-{}", &hex[..8], &hex[8..12], &hex[12..])
        }
        TextFormat::Ulid => {
            let one = |c: &char| TextFormat::Ulid.takes(&format!("{c:0>ULID_LENGTH$}"));
            let kept: String = text.chars().filter(one).collect();
            let digits = last(&kept.to_uppercase(), ULID_LENGTH - 1);
            format!("{digits:0>ULID_LENGTH$}")
        }
        // Letters and digits, four for each three bytes.
        TextFormat::Base64 => {
            let kept: String = text.chars().filter(char::is_ascii_alphanumeric).collect();
            let kept = last(&kept, max.map_or(usize::MAX, |max| max / 4 * 4));
            let width = kept.len().max(min).max(1).next_multiple_of(4);
            format!("{kept:x>width$}")
        }
    }
}

/// Two texts as long as `text`, a value of `format`, that are none.
fn near_misses(format: TextFormat, text: &str) -> [String; 2] {
    let but_last = &text[..text.len() - 1];
    let other = match format {
        // The version is none.
        TextFormat::Uuid => format!("{}0{}", &text[..14], &text[15..]),
        TextFormat::Guid => text.replace('-', "0"),
        // More than 128 bits.
        TextFormat::Ulid => format!("8{}", &text[1..]),
        // A bit past the last byte is set.
        TextFormat::Base64 => format!("{}xx==", &text[..text.len() - 4]),
        TextFormat::Email => but_last.to_string(),
    };
    [format!("{but_last}-"), other]
}

/// The end of a sample email address with `local` characters before it: the longest of these that
/// `max` characters leave room for.
pub fn email_domain(max: Option<usize>, local: usize) -> &'static str {
    let room = max.map_or(usize::MAX, |max| max.saturating_sub(local.max(1)));
    (["@example.com", "@b.c"].into_iter())
        .find(|domain| domain.len() <= room)
        .unwrap_or("@b")
}

/// The limit of the column a function writes, as its condition states it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ColumnLimit {
    pub entity: String,
    pub column: String,
    /// One of [`Limit::parts`].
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

    /// The condition's name: `Range_Order_quantity`, `Length_Order_email` or
    /// `Format_Order_email`.
    pub fn id(&self) -> String {
        let kind = match self.limit {
            Limit::Range(_) => "Range",
            Limit::Text {
                format: Some(_), ..
            } => "Format",
            Limit::Text { .. } => "Length",
        };
        format!("{kind}_{}_{}", self.entity, self.column)
    }

    /// The condition in words: `Order.quantity is from 1 to 100`.
    pub fn label(&self) -> String {
        let verb = match self.limit {
            Limit::Range(_)
            | Limit::Text {
                format: Some(_), ..
            } => "is",
            Limit::Text { .. } => "has",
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

    fn email(min: u32, max: Option<u32>) -> Limit {
        let format = Some(TextFormat::Email);
        Limit::Text { min, max, format }
    }

    #[test]
    fn a_sample_has_the_digits_of_its_column() {
        let all = |l: Limit, text: &str| [0, 1, 2].map(|k| l.to_scale(text.to_string(), 3, k));
        assert_eq!(
            all(range("0.0005", "0.5"), "0.0005"),
            ["0.001", "0.002", "0.003"]
        );
        assert_eq!(
            all(range("", "-0.0005"), "-0.0005"),
            ["-0.001", "-0.002", "-0.003"]
        );
        assert_eq!(
            all(range("-0.0005", "0.001"), "-0.0005"),
            ["0.000", "0.001", "0.000"]
        );
        assert_eq!(all(range("0.01", "0.5"), "0.0100"), ["0.0100"; 3]);
    }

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
        let length = |min, max| Limit::Text {
            min,
            max,
            format: None,
        };
        let text = |l: Limit, s: &str| l.fit(&TEXT, s.to_string(), 0);
        assert_eq!(text(length(4, None), "s1"), "xxs1");
        assert_eq!(text(length(0, Some(2)), "s12"), "12");
        assert_eq!(text(length(1, Some(50)), "s"), "s");
        assert_eq!(text(email(0, None), "s1"), "s1@example.com");
        assert_eq!(text(email(0, None), "é'\"😀"), "'@example.com");
        assert_eq!(text(email(0, None), "é"), "x@example.com");
        assert_eq!(text(email(16, Some(20)), "s1"), "xxs1@example.com");
        assert_eq!(text(email(0, Some(6)), "s1"), "s1@b.c");
        assert_eq!(text(email(0, Some(3)), "s12"), "2@b");
    }

    #[test]
    fn a_sample_of_a_format_has_it_and_a_miss_of_it_alone_has_the_length() {
        for (format, min, max) in [
            (TextFormat::Uuid, 0, None),
            (TextFormat::Guid, 1, Some(40)),
            (TextFormat::Ulid, 26, Some(26)),
            (TextFormat::Base64, 0, None),
            (TextFormat::Base64, 5, Some(11)),
            (TextFormat::Base64, 0, Some(4)),
        ] {
            let limit = Limit::Text {
                min,
                max,
                format: Some(format),
            };
            let samples: Vec<String> = ([
                "s008",
                "s009",
                "s010",
                "s1",
                "",
                "é😀",
                "a-long-er_sample.text.18",
            ]
            .iter())
            .map(|text| limit.fit(&TEXT, text.to_string(), 0))
            .collect();
            assert!(
                samples.iter().all(|s| limit.takes(s)),
                "{format:?} {samples:?}"
            );
            assert!(
                samples[..3].is_sorted_by(|a, b| a < b),
                "{format:?} {samples:?}"
            );
            let misses = limit.misses(&TEXT);
            assert!(
                misses.iter().all(|s| !limit.takes(s)),
                "{format:?} {misses:?}"
            );
            let of_length = |s: &&String| {
                let n = s.len() as u32;
                n >= min && max.is_none_or(|max| n <= max)
            };
            assert!(
                misses.iter().filter(of_length).count() >= 2,
                "{format:?} {misses:?}"
            );
        }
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
        let length = |min, max| {
            let format = None;
            Limit::Text { min, max, format }.misses(&TEXT)
        };
        assert_eq!(length(4, Some(5)), ["xxx", "xxxxxx"]);
        // An empty text is no value of a trace line.
        assert_eq!(length(1, Some(3)), ["xxxx"]);
        assert!(length(1, None).is_empty());
        assert_eq!(email(0, None).misses(&TEXT), ["x", "x@"]);
        assert_eq!(
            email(3, Some(5)).misses(&TEXT),
            ["xx", "xx@b.c", "xxx", "xx@"]
        );
    }
}
