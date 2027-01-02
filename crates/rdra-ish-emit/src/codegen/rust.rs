//! The Rust printer, in the shapes of docs/design/algebraic-codegen.md, "Generated code
//! style": opaque ids and scalars made by `From` / `TryFrom` / `FromStr`, value sets with
//! `FromStr`, sealed state types told apart by `kind()`, flat `<Entity>Row` types with
//! `TryFrom<Row>`, and transitions that return `Result<_, <UseCase>Error>`. No generated code
//! panics. Standard types are written by path, so a model type named `String`, `Option` or
//! `Error` shadows nothing.

use std::collections::BTreeMap;

use rdra_ish_syntax::ast::ArithOp;

use super::ir::{
    Amount, Assigned, ChangedRows, CondGuard, DateLine, DateLocal, DomainModel, EachTotal, Expr,
    Field, FieldType, FnDecl, FnInput, InputType, Limit, ListDecl, Local, Operand, RecordDecl,
    RecordKind, RowDecl, RowKey, Scalar, Step, UseCaseErrorDecl, SENSITIVE,
};
use super::limit::LARGEST_INT;
use super::{header_lines, obligation_lines, one_line, string_literal, text_format, Options};

pub(super) const OPTION: &str = "::core::option::Option";
pub(super) const STRING: &str = "::std::string::String";

pub(super) const RESULT: &str = "::core::result::Result";
const VEC: &str = "::std::vec::Vec";
const FMT: &str = "::core::fmt";

/// `From::from` of the state type `sum`, as a path to call.
pub(super) fn sum_from(domain: &DomainModel, sum: &str) -> String {
    sum_call(domain, sum, ("From", "from"))
}

/// `TryFrom::try_from` of the state type `sum`, as a path to call.
pub(super) fn sum_try_from(domain: &DomainModel, sum: &str) -> String {
    sum_call(domain, sum, ("TryFrom", "try_from"))
}

/// The method of a column `from`, which every state holds, would hide `<sum>::from`.
fn sum_call(domain: &DomainModel, sum: &str, (of, call): (&str, &str)) -> String {
    let hidden = (domain.sums.iter())
        .find(|s| s.name == sum)
        .is_some_and(|s| s.shared_fields().iter().any(|f| f.name == call));
    if hidden {
        format!("<{sum} as ::core::convert::{of}<_>>::{call}")
    } else {
        format!("{sum}::{call}")
    }
}

/// The most arguments a function takes before clippy's `too_many_arguments` would flag it.
const MANY_ARGUMENTS: usize = 7;

pub(super) fn print(
    domain: &DomainModel,
    options: &Options,
    traces: Option<&super::conformance::Traces>,
) -> String {
    let mut out = String::new();
    for line in header_lines(options) {
        out.push_str(&comment(&line));
    }
    out.push_str("//\n");
    for line in obligation_lines(domain) {
        out.push_str(&comment(&line));
    }
    for line in super::conformance_lines(domain, traces, "conform", "ConformancePort") {
        out.push_str(&comment(&line));
    }
    out.push('\n');
    out.push_str("//! The data layer and the use cases of the model, as `rdra-ish codegen` generates them.\n\n");

    print_boundary(&mut out);
    let serde = options.serde;

    out.push_str("// ── Scalars: replace with the project's own types if it has them ──\n\n");
    for scalar in Scalar::PRELUDE {
        print_scalar(scalar, serde, &mut out);
    }

    if domain.has_marks() {
        out.push_str(SENSITIVE_TYPE);
    }

    out.push_str(COMPARE_DECIMALS);
    for format in text_format::checked(domain) {
        out.push_str(text_format::rust(format).code);
    }
    if (domain.fns.iter()).any(|f| f.locals.iter().any(|l| !l.is_whole())) {
        out.push_str(CALCULATE);
    }
    if domain.adds_decimals() {
        out.push_str(SUM_DECIMALS);
    }
    out.push_str(ORDER_OF_SCALARS);
    if domain.moves_dates() {
        out.push_str(MOVED);
    }

    let ceilings = domain.ceilings();
    if !ceilings.is_empty() {
        out.push_str("// ── Ceilings: the Int range the model was checked at; raise them to the project's own ──\n\n");
    }
    for c in ceilings {
        out.push_str(&doc(&c.doc(), ""));
        out.push_str(&format!(
            "pub const {}: i64 = {};\n\n",
            c.name(super::Lang::Rust),
            c.value()
        ));
    }

    if !domain.ids.is_empty() {
        out.push_str("// ── Ids ──\n\n");
    }
    for id in &domain.ids {
        print_id(domain, id, serde, &mut out);
    }

    if !domain.enums.is_empty() {
        out.push_str("// ── Value sets ──\n\n");
    }
    for decl in &domain.enums {
        print_enum(decl, serde, &mut out);
    }

    for kind in [RecordKind::Entity, RecordKind::Dto] {
        let records: Vec<_> = domain.records.iter().filter(|r| r.kind == kind).collect();
        if records.is_empty() {
            continue;
        }
        out.push_str(match kind {
            RecordKind::Entity => "// ── Entities ──\n\n",
            RecordKind::Dto => "// ── DTOs ──\n\n",
        });
        for record in records {
            let mut lines = record.doc.clone();
            lines.push(match kind {
                RecordKind::Entity if record.row.is_some() => format!(
                    "A record of entity {0}, with the values of its marked columns wrapped. A store holds it as [`{1}`]: `from_row` (or `From`) reads one, `into_row` writes one.",
                    record.id,
                    record.stored().0
                ),
                RecordKind::Entity => format!(
                    "A record of entity {}: it has no states, so it is its own row, and the types of its fields are what it keeps.",
                    record.id
                ),
                RecordKind::Dto => format!("The fields of DTO {}.", record.id),
            });
            out.push_str(&doc(&lines, ""));
            match &record.row {
                // Over the wire as its row, like a state type.
                Some(row) => {
                    out.push_str(&derive("Debug, Clone, PartialEq, Eq", serde));
                    if serde {
                        out.push_str(&format!(
                            "#[serde(from = \"{0}\", into = \"{0}\")]\n",
                            row.name
                        ));
                    }
                }
                None => out.push_str(&flat_derive(&record.fields, serde)),
            }
            let fields = record.fields.iter().map(|f| &f.wire);
            out.push_str(allow_spellings(
                fields.chain(record.lists.iter().map(|l| &l.wire)),
            ));
            out.push_str(&format!("pub struct {} {{\n", record.name));
            for field in &record.fields {
                out.push_str(&field_doc(field, "    "));
                out.push_str(&serde_rename(&field.wire, serde && record.row.is_none()));
                out.push_str(&format!(
                    "    pub {}: {},\n",
                    ident(&field.wire),
                    typed(field)
                ));
            }
            for list in &record.lists {
                out.push_str(&list_doc(list));
                out.push_str(&serde_rename(&list.wire, serde));
                out.push_str(&format!(
                    "    pub {}: {},\n",
                    ident(&list.wire),
                    list_type(list, "")
                ));
            }
            out.push_str("}\n\n");
            match &record.row {
                Some(row) => print_record_row(record, row, serde, &mut out),
                None => out.push_str(&redacted_debug_with(
                    &record.name,
                    &record.fields,
                    &record.lists,
                )),
            }
        }
    }
    if !domain.sums.is_empty() {
        out.push_str("// ── Entities with states ──\n\n");
    }
    for sum in &domain.sums {
        print_sum(sum, serde, &mut out);
    }
    print_functions(domain, serde, &mut out);
    print_validators(domain, &mut out);
    print_rows(domain, serde, &mut out);
    print_dispatchers(domain, &mut out);
    super::writes::rust::print(domain, &mut out);
    super::rust_port::print_port(domain, &mut out);
    if options.skeletons {
        super::service::rust::print(domain, &mut out);
    }
    while out.ends_with("\n\n") {
        out.pop();
    }
    out
}

/// `InvalidValue` and the shape checks of the prelude scalars: every parser of the output
/// refuses text through them.
fn print_boundary(out: &mut String) {
    out.push_str(&format!(
        r#"// ── Boundary: what a parser of this module refuses ──

/// Text that is no value of the type a parser makes: an id, a scalar, or a value set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidValue {{
    /// The type the text was parsed as.
    pub type_name: &'static str,
    /// The text.
    pub value: {STRING},
}}

impl {FMT}::Display for InvalidValue {{
    fn fmt(&self, f: &mut {FMT}::Formatter<'_>) -> {FMT}::Result {{
        write!(f, "{{:?}} is no value of {{}}", self.value, self.type_name)
    }}
}}

impl ::std::error::Error for InvalidValue {{}}

/// Whether `text` is all ASCII digits, and not empty.
fn rdra_is_digits(text: &str) -> bool {{
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}}

/// Whether `text` is numbers split by `sep`, each with the digits of its number in `most` and
/// not above it.
fn rdra_is_groups(text: &str, sep: char, most: &[&str]) -> bool {{
    let mut parts = text.split(sep);
    most.iter().all(|m| parts.next().is_some_and(|p| p.len() == m.len() && rdra_is_digits(p) && p <= *m))
        && parts.next().is_none()
}}

/// Whether `text` is decimal text: an optional `-`, digits, and optionally `.` and digits.
fn rdra_is_decimal(text: &str) -> bool {{
    let digits = text.strip_prefix('-').unwrap_or(text);
    match digits.split_once('.') {{
        {OPTION}::Some((whole, fraction)) => rdra_is_digits(whole) && rdra_is_digits(fraction),
        {OPTION}::None => rdra_is_digits(digits),
    }}
}}

/// Whether `text` is an ISO 8601 date, `YYYY-MM-DD`, of a day the calendar has. It has no year 0,
/// and PostgreSQL takes none.
fn rdra_is_date(text: &str) -> bool {{
    let &[a, b, c, d, b'-', e, f, b'-', g, h] = text.as_bytes() else {{
        return false;
    }};
    if ![a, b, c, d, e, f, g, h].iter().all(u8::is_ascii_digit) {{
        return false;
    }}
    let two = |a: u8, b: u8| u32::from(a - b'0') * 10 + u32::from(b - b'0');
    let (year, month, day) = (two(a, b) * 100 + two(c, d), two(e, f), two(g, h));
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {{
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }};
    year >= 1 && (1..=12).contains(&month) && day >= 1 && day <= days
}}

/// Whether `text` is an ISO 8601 date and time with an offset:
/// `YYYY-MM-DDTHH:MM`, optionally `:SS`, and then `.` and up to nine digits, then `Z` or `+HH:MM` / `-HH:MM`,
/// under 16 hours, in the years 1 to 9999 also in UTC: a database holds no other.
fn rdra_is_date_time(text: &str) -> bool {{
    let {OPTION}::Some((date, time)) = text.split_once('T') else {{
        return false;
    }};
    let (clock, zone_ok) = match time.strip_suffix('Z') {{
        {OPTION}::Some(clock) => (clock, true),
        {OPTION}::None => match time.rfind(['+', '-']) {{
            {OPTION}::Some(at) => (&time[..at], rdra_is_groups(&time[at + 1..], ':', &["15", "59"])),
            {OPTION}::None => return false,
        }},
    }};
    let clock_ok = match clock.split_once('.') {{
        {OPTION}::Some((whole, fraction)) => {{
            rdra_is_groups(whole, ':', &["23", "59", "59"]) && rdra_is_digits(fraction) && fraction.len() <= 9
        }}
        {OPTION}::None => rdra_is_groups(clock, ':', &["23", "59", "59"]) || rdra_is_groups(clock, ':', &["23", "59"]),
    }};
    // An offset moves a time by less than a day, so only the first and the last day can leave the years.
    // PostgreSQL rounds a fraction to six digits.
    rdra_is_date(date)
        && clock_ok
        && zone_ok
        && (date != "0001-01-01" || rdra_instant(text) >= rdra_instant("0001-01-01T00:00Z"))
        && (date != "9999-12-31" || rdra_instant(text) < rdra_instant("9999-12-31T23:59:59.9999995Z"))
}}

"#
    ));
}

/// The order of two decimal texts by the number each writes.
pub(super) const COMPARE_DECIMALS: &str = r#"/// The order of two decimal texts by the number each writes.
fn rdra_compare_decimals(a: &str, b: &str) -> ::core::cmp::Ordering {
    let ((a_minus, a_whole, a_fraction), (b_minus, b_whole, b_fraction)) = (rdra_decimal(a), rdra_decimal(b));
    // Without leading zeros the longer whole part is the larger one.
    let size = ::core::cmp::Ord::cmp(&(a_whole.len(), a_whole, a_fraction), &(b_whole.len(), b_whole, b_fraction));
    match (a_minus, b_minus) {
        (false, false) => size,
        (true, true) => size.reverse(),
        (true, false) => ::core::cmp::Ordering::Less,
        (false, true) => ::core::cmp::Ordering::Greater,
    }
}

/// Whether a decimal is below zero, and the digits of its whole part and of its fraction
/// without the zeros that do not count: `-0` and `0.00` are both zero.
fn rdra_decimal(text: &str) -> (bool, &str, &str) {
    let digits = text.trim_start_matches('-');
    let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));
    let (whole, fraction) = (whole.trim_start_matches('0'), fraction.trim_end_matches('0'));
    let zero = whole.is_empty() && fraction.is_empty();
    (text.starts_with('-') && !zero, whole, fraction)
}

"#;

/// A `@derived` number, calculated on the digits: a binary fraction holds no cent exactly.
const CALCULATE: &str = r#"/// `a` `op` `b`, rounded half away from zero to `scale` digits after the point, as a database rounds:
/// `None` where it does not fit in `precision` digits, or a number in it has more than 38.
fn rdra_calculate(
    a: &str,
    op: char,
    b: &str,
    precision: ::core::option::Option<usize>,
    scale: ::core::option::Option<usize>,
) -> ::core::option::Option<::std::string::String> {
    let power = |n: usize| 10_i128.checked_pow(u32::try_from(n).ok()?).filter(|_| n <= 38);
    let fits = |n: &i128| n.unsigned_abs() < 10_u128.pow(38);
    let units = |text: &str| {
        let (whole, fraction) = text.split_once('.').unwrap_or((text, ""));
        let units = ::std::format!("{whole}{fraction}").parse::<i128>().ok().filter(fits)?;
        (fraction.len() <= 38).then_some((units, fraction.len()))
    };
    let ((x, x_scale), (y, y_scale)) = (units(a)?, units(b)?);
    let digits = if op == '*' { x_scale + y_scale } else { ::core::cmp::max(x_scale, y_scale) };
    let aligned = |n: i128, scale: usize| n.checked_mul(power(digits - scale)?).filter(fits);
    let exact = match op {
        '*' => x.checked_mul(y),
        '-' => aligned(x, x_scale)?.checked_sub(aligned(y, y_scale)?),
        _ => aligned(x, x_scale)?.checked_add(aligned(y, y_scale)?),
    }
    .filter(fits)?;
    let kept = scale.map_or(digits, |scale| ::core::cmp::min(scale, digits));
    // A number of 38 digits is less than half of a larger power.
    let rounded = power(digits - kept).map_or(0, |unit| (exact + exact.signum() * (unit / 2)) / unit);
    let text = ::std::format!("{:0>1$}", rounded.unsigned_abs(), kept + 1);
    let (whole, fraction) = text.split_at(text.len() - kept);
    let after = scale.unwrap_or(0);
    if precision.is_some_and(|most| whole != "0" && whole.len() + after > most) {
        return ::core::option::Option::None;
    }
    let (sign, point) = (if rounded < 0 { "-" } else { "" }, if kept + after > 0 { "." } else { "" });
    ::core::option::Option::Some(::std::format!("{sign}{whole}{point}{fraction:0<after$}"))
}

"#;

/// A sum of amounts of any size, on the digits.
const SUM_DECIMALS: &str = r#"/// The sum of decimal texts, exact at any size.
fn rdra_sum_decimals(texts: impl ::core::iter::Iterator<Item = ::std::string::String>) -> ::std::string::String {
    // What each decimal place comes to, the lowest first: `places` of them are after the point.
    let (mut sums, mut places) = (::std::vec![0_i64], 0);
    for text in texts {
        let (minus, whole, fraction) = rdra_decimal(&text);
        while places < fraction.len() {
            sums.insert(0, 0);
            places += 1;
        }
        let first = places - fraction.len();
        for (i, digit) in fraction.bytes().rev().chain(whole.bytes().rev()).enumerate() {
            if first + i == sums.len() {
                sums.push(0);
            }
            let digit = i64::from(digit - b'0');
            sums[first + i] += if minus { -digit } else { digit };
        }
    }
    // One digit each, and what is left past the highest.
    let carried = |sums: &[i64], sign: i64| {
        let (mut digits, mut carry) = (::std::vec::Vec::new(), 0);
        for sum in sums {
            let n = sign * sum + carry;
            digits.push(n.rem_euclid(10));
            carry = n.div_euclid(10);
        }
        while carry > 0 {
            digits.push(carry % 10);
            carry /= 10;
        }
        (digits, carry)
    };
    let (mut digits, carry) = carried(&sums, 1);
    let minus = carry < 0;
    if minus {
        digits = carried(&sums, -1).0;
    }
    let text: ::std::string::String = digits.iter().rev().map(::std::string::ToString::to_string).collect();
    let (whole, fraction) = text.split_at(text.len() - places);
    let (sign, point) = (if minus { "-" } else { "" }, if places > 0 { "." } else { "" });
    ::std::format!("{sign}{whole}{point}{fraction}")
}

"#;

/// What `Money`, `Decimal` and `DateTime` are compared and hashed by: the value, since several
/// texts write one value and the order of the texts is not the order of the values.
const ORDER_OF_SCALARS: &str = r#"/// The seconds of a date and time on one scale for every offset, and the digits of its fraction
/// without trailing zeros.
fn rdra_instant(text: &str) -> (i64, &str) {
    let num = |from: usize, to: usize| -> i64 {
        text.get(from..to).and_then(|t| t.parse().ok()).unwrap_or(0)
    };
    let zone = text.get(16..).and_then(|t| t.find(['Z', '+', '-'])).map_or(text.len(), |i| i + 16);
    let fraction = text.get(20..zone).unwrap_or("").trim_end_matches('0');
    let minutes = num(zone + 1, zone + 3) * 60 + num(zone + 4, zone + 6);
    let offset = if text.get(zone..).is_some_and(|t| t.starts_with('-')) { -minutes } else { minutes };
    // Days on the proleptic Gregorian calendar, with a year that starts in March.
    let month = (num(5, 7) + 9) % 12;
    let year = num(0, 4) + 400 - i64::from(month >= 10);
    let days = 365 * year + year / 4 - year / 100 + year / 400 + (153 * month + 2) / 5 + num(8, 10);
    // A time without seconds ends where they would start.
    let second = if zone > 16 { num(17, 19) } else { 0 };
    (((days * 24 + num(11, 13)) * 60 + num(14, 16) - offset) * 60 + second, fraction)
}

"#;

/// A date moved by some time, on the calendar of its own text.
const MOVED: &str = r#"/// The date, or the date and time, `minutes` later than `text`, in the same offset: a day is 24
/// hours. `None` where it leaves the years 1 to 9999.
fn rdra_moved<T: ::core::convert::TryFrom<::std::string::String>>(text: &str, minutes: i64) -> ::core::option::Option<T> {
    let num = |from: usize, to: usize| -> i64 {
        text.get(from..to).and_then(|t| t.parse().ok()).unwrap_or(0)
    };
    // Days on the proleptic Gregorian calendar, with a year that starts in March: day 0 is the first.
    let march = (num(5, 7) + 9) % 12;
    let from = num(0, 4) + 400 - i64::from(march >= 10);
    let day = 365 * from + from / 4 - from / 100 + from / 400 + (153 * march + 2) / 5 + num(8, 10) - 1;
    let at = ((day * 24 + num(11, 13)) * 60 + num(14, 16)).checked_add(minutes).filter(|at| *at >= 0)?;
    let days = at / 1440;
    // Eras of 400 years have the same days.
    let in_era = days % 146_097;
    let of_era = (in_era - in_era / 1460 + in_era / 36_524 - in_era / 146_096) / 365;
    let of_year = in_era - (365 * of_era + of_era / 4 - of_era / 100);
    let month = (5 * of_year + 2) / 153;
    let year = of_era + 400 * (days / 146_097 - 1) + i64::from(month >= 10);
    let date = ::std::format!("{year:04}-{:02}-{:02}", (month + 2) % 12 + 1, of_year - (153 * month + 2) / 5 + 1);
    if text.len() == 10 {
        return T::try_from(date).ok();
    }
    let rest = text.get(16..)?;
    T::try_from(::std::format!("{date}T{:02}:{:02}{rest}", at / 60 % 24, at % 60)).ok()
}

"#;

fn print_scalar(scalar: Scalar, serde: bool, out: &mut String) {
    let (check, shape) = match scalar {
        Scalar::Money | Scalar::Decimal => (
            "rdra_is_decimal",
            "decimal text (an optional `-`, digits, and optionally `.` and digits)",
        ),
        Scalar::Date => ("rdra_is_date", "an ISO 8601 date, `YYYY-MM-DD`"),
        _ => (
            "rdra_is_date_time",
            "an ISO 8601 date and time with `Z` or an offset",
        ),
    };
    let name = scalar.name();
    let compared = match scalar {
        Scalar::Money | Scalar::Decimal => Some(
            "Compared by the number and not by the text: `9` is less than `10`, and `1.0` equals `1.00`.",
        ),
        Scalar::DateTime => Some(
            "Compared by the instant and not by the text: `09:00:00+09:00` equals `00:00:00Z` of the same day.",
        ),
        _ => None,
    };
    out.push_str(&doc(
        &[
            scalar.default_doc().to_string(),
            format!("Made only by `TryFrom<String>` and `FromStr`, which take {shape} and refuse other text with [`InvalidValue`]."),
        ]
        .into_iter()
        .chain(compared.map(str::to_string))
        .collect::<Vec<_>>(),
        "",
    ));
    // What the type is hashed by, and its order: a date's text already orders as its days do.
    let by_value = match scalar {
        Scalar::Money | Scalar::Decimal => Some((
            "rdra_decimal(&self.0)",
            "rdra_compare_decimals(&self.0, &other.0)",
        )),
        Scalar::DateTime => Some((
            "rdra_instant(&self.0)",
            "::core::cmp::Ord::cmp(&rdra_instant(&self.0), &rdra_instant(&other.0))",
        )),
        _ => None,
    };
    out.push_str(&derive(
        if by_value.is_some() {
            "Debug, Clone"
        } else {
            "Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord"
        },
        serde,
    ));
    if serde {
        // Deserialized through `TryFrom<String>`, so the wire is parsed as `FromStr` parses it.
        out.push_str(&format!("#[serde(try_from = \"{STRING}\")]\n"));
    }
    out.push_str(&format!("pub struct {name}({STRING});\n\n"));
    out.push_str(&format!(
        r#"impl {name} {{
    /// The text it holds.
    pub fn as_str(&self) -> &str {{
        &self.0
    }}
}}

impl ::core::convert::TryFrom<{STRING}> for {name} {{
    type Error = InvalidValue;

    /// The value of `text`, or [`InvalidValue`] when it is not {shape}.
    fn try_from(text: {STRING}) -> {RESULT}<Self, InvalidValue> {{
        if {check}(&text) {{
            {RESULT}::Ok(Self(text))
        }} else {{
            {RESULT}::Err(InvalidValue {{ type_name: "{name}", value: text }})
        }}
    }}
}}

impl ::core::str::FromStr for {name} {{
    type Err = InvalidValue;

    fn from_str(text: &str) -> {RESULT}<Self, InvalidValue> {{
        <Self as ::core::convert::TryFrom<{STRING}>>::try_from(text.to_string())
    }}
}}

impl {FMT}::Display for {name} {{
    fn fmt(&self, f: &mut {FMT}::Formatter<'_>) -> {FMT}::Result {{
        f.write_str(&self.0)
    }}
}}

"#
    ));
    if let Some((key, order)) = by_value {
        out.push_str(&format!(
            r#"impl ::core::cmp::PartialEq for {name} {{
    fn eq(&self, other: &Self) -> bool {{
        ::core::cmp::Ord::cmp(self, other).is_eq()
    }}
}}

impl ::core::cmp::Eq for {name} {{}}

impl ::core::cmp::PartialOrd for {name} {{
    fn partial_cmp(&self, other: &Self) -> {OPTION}<::core::cmp::Ordering> {{
        {OPTION}::Some(::core::cmp::Ord::cmp(self, other))
    }}
}}

impl ::core::cmp::Ord for {name} {{
    fn cmp(&self, other: &Self) -> ::core::cmp::Ordering {{
        {order}
    }}
}}

impl ::core::hash::Hash for {name} {{
    fn hash<H: ::core::hash::Hasher>(&self, state: &mut H) {{
        ::core::hash::Hash::hash(&{key}, state);
    }}
}}

"#
        ));
    }
}

/// The id of a key over several columns: a struct of them.
fn print_key(domain: &DomainModel, id: &super::ir::IdDecl, serde: bool, out: &mut String) {
    out.push_str(&doc(
        &[format!(
            "The id of entity {}: the columns of its primary key.",
            id.entity
        )],
        "",
    ));
    let copy = if is_copy(domain, &FieldType::Id(id.name.clone())) {
        "Copy, "
    } else {
        ""
    };
    out.push_str(&derive(
        &format!("Debug, Clone, {copy}PartialEq, Eq, Hash"),
        serde,
    ));
    out.push_str(&allow_names(&id.parts));
    out.push_str(&format!("pub struct {} {{\n", id.name));
    for field in &id.parts {
        out.push_str(&field_doc(field, "    "));
        out.push_str(&serde_rename(&field.wire, serde));
        out.push_str(&format!(
            "    pub {}: {},\n",
            ident(&field.wire),
            typed(field)
        ));
    }
    out.push_str("}\n\n");
}

/// The id `key` of a row whose fields `read` reads: its key column, or a literal of the key's
/// struct.
pub(super) fn key_of(key: &RowKey, read: impl Fn(&Field) -> String) -> String {
    key.column().map_or_else(
        || {
            let parts: Vec<String> = key
                .parts
                .iter()
                .map(|f| format!("{}: {}", ident(&f.wire), read(f)))
                .collect();
            format!("{} {{ {} }}", key.ty, parts.join(", "))
        },
        &read,
    )
}

/// Whether the id `key` of the row whose columns `read` spells is not the id at `id`.
fn key_differs(key: &RowKey, read: impl Fn(&Field) -> String, id: &str) -> String {
    match key.column() {
        Some(f) => format!("{} != {id}", read(f)),
        None => key
            .parts
            .iter()
            .map(|f| format!("{} != {id}.{}", read(f), ident(&f.wire)))
            .collect::<Vec<_>>()
            .join(" || "),
    }
}

fn print_id(domain: &DomainModel, id: &super::ir::IdDecl, serde: bool, out: &mut String) {
    if !id.parts.is_empty() {
        return print_key(domain, id, serde, out);
    }
    let name = &id.name;
    if let Some(parent) = &id.alias {
        // Re-export the tuple constructor as well as the type.
        out.push_str(&format!("pub use self::{parent} as {name};\n\n"));
        return;
    }
    let repr = scalar(id.repr);
    let copy = matches!(id.repr, Scalar::Int | Scalar::Bool);
    out.push_str(&doc(
        &[
            format!("The id of entity {}.", id.entity),
            format!(
                "Any `{}` is one: made by `From` (so `TryFrom`) and `FromStr`, read by `get`.",
                repr.trim_start_matches("::std::string::")
            ),
        ],
        "",
    ));
    let copy_derive = if copy { "Copy, " } else { "" };
    out.push_str(&derive(
        &format!("Debug, Clone, {copy_derive}PartialEq, Eq, Hash, PartialOrd, Ord"),
        serde,
    ));
    if serde {
        out.push_str("#[serde(transparent)]\n");
    }
    out.push_str(&format!("pub struct {name}({repr});\n\n"));
    let get = if copy {
        format!("    /// The value it holds.\n    pub fn get(self) -> {repr} {{\n        self.0\n    }}\n")
    } else {
        format!("    /// The value it holds.\n    pub fn get(&self) -> &{repr} {{\n        &self.0\n    }}\n")
    };
    out.push_str(&format!("impl {name} {{\n{get}}}\n\n"));
    out.push_str(&format!(
        "impl ::core::convert::From<{repr}> for {name} {{\n    fn from(value: {repr}) -> Self {{\n        Self(value)\n    }}\n}}\n\n"
    ));
    let parse = match id.repr {
        Scalar::Int => format!("text.parse::<i64>().map(Self).map_err(|_| InvalidValue {{ type_name: \"{name}\", value: text.to_string() }})"),
        Scalar::Bool => format!("text.parse::<bool>().map(Self).map_err(|_| InvalidValue {{ type_name: \"{name}\", value: text.to_string() }})"),
        Scalar::String => format!("{RESULT}::Ok(Self(text.to_string()))"),
        other => format!(
            "text.parse::<{}>().map(Self).map_err(|e| InvalidValue {{ type_name: \"{name}\", value: e.value }})",
            other.name()
        ),
    };
    out.push_str(&format!(
        "impl ::core::str::FromStr for {name} {{\n    type Err = InvalidValue;\n\n    fn from_str(text: &str) -> {RESULT}<Self, InvalidValue> {{\n        {parse}\n    }}\n}}\n\n"
    ));
    out.push_str(&format!(
        "impl {FMT}::Display for {name} {{\n    fn fmt(&self, f: &mut {FMT}::Formatter<'_>) -> {FMT}::Result {{\n        {FMT}::Display::fmt(&self.0, f)\n    }}\n}}\n\n"
    ));
}

fn print_enum(decl: &super::ir::EnumDecl, serde: bool, out: &mut String) {
    let mut lines = decl.doc.clone();
    lines.push(
        "Parsed from its wire spelling by `FromStr`, printed by `as_str` and `Display`."
            .to_string(),
    );
    out.push_str(&doc(&lines, ""));
    out.push_str(&derive(
        "Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord",
        serde,
    ));
    if decl
        .values
        .iter()
        .any(|v| !is_upper_camel(&variant_ident(&v.ident)))
    {
        out.push_str("#[allow(non_camel_case_types)] // the model's spelling of a value\n");
    }
    out.push_str(&format!("pub enum {} {{\n", decl.name));
    for value in &decl.values {
        let mut lines = Vec::new();
        if let Some(label) = &value.label {
            lines.push(label.clone());
        }
        lines.push(format!("`{}`", value.wire));
        out.push_str(&doc(&lines, "    "));
        if serde {
            out.push_str(&format!(
                "    #[serde(rename = {})]\n",
                string_literal(&value.wire)
            ));
        }
        out.push_str(&format!("    {},\n", variant_ident(&value.ident)));
    }
    out.push_str("}\n\n");
    out.push_str(&format!("impl {} {{\n", decl.name));
    out.push_str("    /// Every value, in declaration order.\n");
    out.push_str(&format!(
        "    pub const ALL: [Self; {}] = [{}];\n\n",
        decl.values.len(),
        decl.values
            .iter()
            .map(|v| format!("Self::{}", variant_ident(&v.ident)))
            .collect::<Vec<_>>()
            .join(", ")
    ));
    out.push_str("    /// The value as the model spells it.\n");
    out.push_str("    pub fn as_str(self) -> &'static str {\n        match self {\n");
    for value in &decl.values {
        out.push_str(&format!(
            "            Self::{} => {},\n",
            variant_ident(&value.ident),
            string_literal(&value.wire)
        ));
    }
    out.push_str("        }\n    }\n}\n\n");
    out.push_str(&format!(
        "impl ::core::str::FromStr for {name} {{\n    type Err = InvalidValue;\n\n    /// The value the model spells `text`, or [`InvalidValue`].\n    fn from_str(text: &str) -> {RESULT}<Self, InvalidValue> {{\n        Self::ALL\n            .into_iter()\n            .find(|v| v.as_str() == text)\n            .ok_or_else(|| InvalidValue {{ type_name: {lit}, value: text.to_string() }})\n    }}\n}}\n\n",
        name = decl.name,
        lit = string_literal(&decl.name)
    ));
    out.push_str(&format!(
        "impl {FMT}::Display for {} {{\n    fn fmt(&self, f: &mut {FMT}::Formatter<'_>) -> {FMT}::Result {{\n        f.write_str(self.as_str())\n    }}\n}}\n\n",
        decl.name
    ));
}

fn print_sum(sum: &super::ir::SumDecl, serde: bool, out: &mut String) {
    for variant in &sum.variants {
        let mut lines = variant.doc.clone();
        for field in &variant.always_null {
            lines.push(format!(
                "`{}`: {}",
                field.wire,
                field.doc.last().cloned().unwrap_or_default()
            ));
        }
        lines.push(
            "Sealed: only a transition function and `from_row` make one. Its fields are private, and read by the methods of the same name.".to_string(),
        );
        out.push_str(&doc(&lines, ""));
        out.push_str("#[derive(Debug, Clone, PartialEq, Eq)]\n");
        out.push_str(&allow_names(&variant.fields));
        out.push_str(&format!("pub struct {} {{\n", variant.name));
        for field in &variant.fields {
            out.push_str(&doc(&field.doc, "    "));
            out.push_str(&format!("    {}: {},\n", ident(&field.name), typed(field)));
        }
        out.push_str("}\n\n");
        if !variant.fields.is_empty() {
            out.push_str(&allow_names(&variant.fields));
            out.push_str(&allow_accessor_names(&variant.fields));
            out.push_str(&format!("impl {} {{\n", variant.name));
            for field in &variant.fields {
                let body = if field.nullable {
                    format!("self.{}.as_ref()", ident(&field.name))
                } else {
                    format!("&self.{}", ident(&field.name))
                };
                out.push_str(&format!(
                    "    /// The column `{}`.\n    pub fn {}(&self) -> {} {{\n        {body}\n    }}\n",
                    field.wire,
                    ident(&field.name),
                    borrowed(field)
                ));
            }
            out.push_str("}\n\n");
        }
    }
    out.push_str(&doc(
        &[
            format!("Which state a {} is in: its discriminant.", sum.entity),
            format!(
                "The domain's own: the tag column `{}` lives only in [`{}`].",
                sum.tag.wire, sum.row
            ),
        ],
        "",
    ));
    out.push_str(&derive(
        "Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord",
        serde,
    ));
    if sum
        .variants
        .iter()
        .any(|v| !is_upper_camel(&variant_ident(&v.value.ident)))
    {
        out.push_str("#[allow(non_camel_case_types)] // the model's spelling of a state\n");
    }
    out.push_str(&format!("pub enum {} {{\n", sum.kind));
    for variant in &sum.variants {
        out.push_str(&format!("    /// The state `{}`.\n", variant.value.wire));
        if serde {
            out.push_str(&format!(
                "    #[serde(rename = {})]\n",
                string_literal(&variant.value.wire)
            ));
        }
        out.push_str(&format!("    {},\n", variant_ident(&variant.value.ident)));
    }
    out.push_str("}\n\n");

    let mut lines = sum.doc.clone();
    lines.push(format!(
        "One of its states, told apart by `kind()`. A store holds it as [`{}`]: `from_row` (or `TryFrom`) reads one, `into_row` (or `From`) writes one.",
        sum.row
    ));
    out.push_str(&doc(&lines, ""));
    // The state types stay sealed: the sum goes over the wire as its row, and comes back only
    // through `from_row`, which refuses a row that fits no state. Only a sum with a row has it.
    let row_serde = serde && matches!(sum.tag.ty, FieldType::Enum(_));
    out.push_str(&derive("Debug, Clone, PartialEq, Eq", row_serde));
    if row_serde {
        out.push_str(&format!(
            "#[serde(try_from = \"{0}\", into = \"{0}\")]\n",
            sum.row
        ));
    }
    if sum
        .variants
        .iter()
        .any(|v| !is_upper_camel(&variant_ident(&v.value.ident)))
    {
        out.push_str("#[allow(non_camel_case_types)] // the model's spelling of a state\n");
    }
    out.push_str(&format!("pub enum {} {{\n", sum.name));
    for variant in &sum.variants {
        out.push_str(&format!(
            "    /// The state `{}`.\n    {}({}),\n",
            variant.value.wire,
            variant_ident(&variant.value.ident),
            variant.name
        ));
    }
    out.push_str("}\n\n");
    out.push_str(&format!("impl {} {{\n", sum.name));
    out.push_str("    /// The state it is in.\n");
    out.push_str(&format!(
        "    pub fn kind(&self) -> {} {{\n        match self {{\n",
        sum.kind
    ));
    for variant in &sum.variants {
        let v = variant_ident(&variant.value.ident);
        out.push_str(&format!("            Self::{v}(_) => {}::{v},\n", sum.kind));
    }
    out.push_str("        }\n    }\n}\n\n");
    // The sum's own methods keep their names.
    const OWN: [&str; 4] = ["kind", "rule_violations", "from_row", "into_row"];
    let shared: Vec<Field> = (sum.shared_fields().into_iter())
        .filter(|f| !OWN.contains(&f.name.as_str()))
        .cloned()
        .collect();
    if !shared.is_empty() {
        out.push_str(&allow_names(&shared));
        out.push_str(&allow_accessor_names(&shared));
        out.push_str(&format!("impl {} {{\n", sum.name));
        for field in &shared {
            let name = ident(&field.name);
            out.push_str(&format!(
                "    /// The column `{}`, which every state holds.\n    pub fn {name}(&self) -> {} {{\n        match self {{\n",
                field.wire,
                borrowed(field)
            ));
            for variant in &sum.variants {
                out.push_str(&format!(
                    "            Self::{}(state) => state.{name}(),\n",
                    variant_ident(&variant.value.ident)
                ));
            }
            out.push_str("        }\n    }\n");
        }
        out.push_str("}\n\n");
    }
    for variant in &sum.variants {
        out.push_str(&format!(
            "impl ::core::convert::From<{0}> for {1} {{\n    fn from(state: {0}) -> Self {{\n        Self::{2}(state)\n    }}\n}}\n\n",
            variant.name,
            sum.name,
            variant_ident(&variant.value.ident)
        ));
    }
}

/// What an accessor of `field` returns.
fn borrowed(field: &Field) -> String {
    let ty = wrapped_type(field_type(&field.ty), field.wrapped);
    if field.nullable {
        format!("{OPTION}<&{ty}>")
    } else {
        format!("&{ty}")
    }
}

/// The type of `field` with its nullability.
pub(super) fn typed(field: &Field) -> String {
    let ty = wrapped_type(field_type(&field.ty), field.wrapped);
    if field.nullable {
        format!("{OPTION}<{ty}>")
    } else {
        ty
    }
}

/// `ty`, or `Sensitive<ty>`.
pub(super) fn wrapped_type(ty: String, wrapped: bool) -> String {
    if wrapped {
        format!("{SENSITIVE}<{ty}>")
    } else {
        ty
    }
}

/// `place`, which holds a value `from` a wrapper or not, by value as a field `to` one or not
/// has it.
fn rewrap(place: String, nullable: bool, from: bool, to: bool) -> String {
    match (from, to, nullable) {
        (true, false, true) => format!("{place}.map({SENSITIVE}::into_exposed)"),
        (true, false, false) => format!("{place}.into_exposed()"),
        (false, true, true) => format!("{place}.map({SENSITIVE}::new)"),
        (false, true, false) => format!("{SENSITIVE}::new({place})"),
        _ => place,
    }
}

/// The non-null value at `place`, out of its wrapper: a place expression.
fn value(place: &str, wrapped: bool) -> String {
    if wrapped {
        format!("*{place}.expose()")
    } else {
        place.to_string()
    }
}

/// `value`, an expression [`value`] returns, by reference.
fn by_ref(value: &str) -> String {
    value
        .strip_prefix('*')
        .map_or_else(|| format!("&{value}"), str::to_string)
}

/// The nullable value at `place` as an `Option` of a reference, out of its wrapper.
fn option_ref(place: &str, wrapped: bool) -> String {
    if wrapped {
        format!("{place}.as_ref().map({SENSITIVE}::expose)")
    } else {
        format!("{place}.as_ref()")
    }
}

/// `place == Some(<v>)`, or with another operator `op`.
fn some_cmp(place: &str, wrapped: bool, op: &str, v: &str) -> String {
    if wrapped {
        format!("{} {op} {OPTION}::Some(&{v})", option_ref(place, true))
    } else {
        format!("{place} {op} {OPTION}::Some({v})")
    }
}

const SENSITIVE_TYPE: &str = r#"// ── Personal data and secrets ──

/// The value of a `@personal` or `@secret` column. `Debug` prints `[REDACTED]`, there is no
/// `Display`, and [`Sensitive::expose`] reads it.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Sensitive<T>(T);

impl<T> Sensitive<T> {
    /// Wraps `value`.
    pub fn new(value: T) -> Self {
        Self(value)
    }

    /// The value itself.
    pub fn expose(&self) -> &T {
        &self.0
    }

    /// The value itself, by value.
    pub fn into_exposed(self) -> T {
        self.0
    }
}

impl<T> ::core::fmt::Debug for Sensitive<T> {
    fn fmt(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
        f.write_str("[REDACTED]")
    }
}

"#;

/// The derives of the flat type `ty` over `fields`: without `Debug` where a field holds the
/// value of a marked column, which [`redacted_debug`] writes.
pub(super) fn flat_derive(fields: &[Field], serde: bool) -> String {
    if fields.iter().any(|f| f.mark.is_some()) {
        derive("Clone, PartialEq, Eq", serde)
    } else {
        derive("Debug, Clone, PartialEq, Eq", serde)
    }
}

/// `Debug` of the flat type `ty`, with the values of its marked columns as `[REDACTED]`;
/// nothing where no column has a mark.
pub(super) fn redacted_debug(ty: &str, fields: &[Field]) -> String {
    redacted_debug_with(ty, fields, &[])
}

/// A list prints as its items do.
fn redacted_debug_with(ty: &str, fields: &[Field], lists: &[ListDecl]) -> String {
    if fields.iter().all(|f| f.mark.is_none()) {
        return String::new();
    }
    let shown: String = (fields.iter())
        .map(|f| {
            let at = format!("self.{}", ident(&f.wire));
            let value = match (f.mark.is_some(), f.nullable) {
                (false, _) => format!("&{at}"),
                (true, false) => format!("&{SENSITIVE}(())"),
                (true, true) => format!("&{at}.as_ref().map(|_| {SENSITIVE}(()))"),
            };
            format!("            .field({}, {value})\n", string_literal(&f.wire))
        })
        .chain(lists.iter().map(|l| {
            let name = string_literal(&l.wire);
            format!("            .field({name}, &self.{})\n", ident(&l.wire))
        }))
        .collect();
    format!(
        "/// The values of the marked columns print as `[REDACTED]`.\nimpl {FMT}::Debug for {ty} {{\n    fn fmt(&self, f: &mut {FMT}::Formatter<'_>) -> {FMT}::Result {{\n        f.debug_struct({})\n{shown}            .finish()\n    }}\n}}\n\n",
        string_literal(ty)
    )
}

/// `<Entity>Row` of a record with a marked column, and the conversions between them.
fn print_record_row(record: &RecordDecl, row: &RowDecl, serde: bool, out: &mut String) {
    out.push_str(&doc(
        &[
            format!(
                "Every column of {} as a store or the wire holds it:",
                record.id
            ),
            "the values of the marked columns are bare here.".to_string(),
        ],
        "",
    ));
    out.push_str(&flat_derive(&row.fields, serde));
    out.push_str(&allow_names(&row.fields));
    out.push_str(&format!("pub struct {} {{\n", row.name));
    for f in &row.fields {
        out.push_str(&format!("    /// The column `{}`.\n", f.wire));
        out.push_str(&serde_rename(&f.wire, serde));
        out.push_str(&format!("    pub {}: {},\n", ident(&f.wire), typed(f)));
    }
    out.push_str("}\n\n");
    out.push_str(&redacted_debug(&row.name, &row.fields));
    let map = |of: &str, from: &[Field], to: &[Field]| -> String {
        (from.iter().zip(to))
            .map(|(f, t)| {
                let at = ident(&f.wire);
                let v = rewrap(format!("{of}.{at}"), f.nullable, f.wrapped, t.wrapped);
                format!("            {at}: {v},\n")
            })
            .collect()
    };
    out.push_str(&format!(
        "impl ::core::convert::From<{row}> for {record} {{\n    /// The record of a row.\n    fn from(row: {row}) -> Self {{\n        Self {{\n{from}        }}\n    }}\n}}\n\nimpl ::core::convert::From<{record}> for {row} {{\n    /// The flat row of a record.\n    fn from(record: {record}) -> Self {{\n        Self {{\n{into}        }}\n    }}\n}}\n\nimpl {record} {{\n    /// The record of a row: [`From`] by name.\n    pub fn from_row(row: {row}) -> Self {{\n        Self::from(row)\n    }}\n\n    /// The flat row of this record: [`From`] by name.\n    pub fn into_row(self) -> {row} {{\n        {row}::from(self)\n    }}\n}}\n\n",
        record = record.name,
        row = row.name,
        from = map("row", &row.fields, &record.fields),
        into = map("record", &record.fields, &row.fields),
    ));
}

/// A field's doc lines, or a line naming its column when it has none.
/// `Vec<OrderLineRequest>`, whose item has the name of the list's DTO with `suffix`.
pub(super) fn list_type(list: &ListDecl, suffix: &str) -> String {
    let ty = format!("{VEC}<{}{suffix}>", list.of);
    if list.nullable {
        format!("{OPTION}<{ty}>")
    } else {
        ty
    }
}

pub(super) fn list_doc(list: &ListDecl) -> String {
    if list.doc.is_empty() {
        format!("    /// The list `{}`.\n", list.wire)
    } else {
        doc(&list.doc, "    ")
    }
}

fn field_doc(field: &Field, indent: &str) -> String {
    if field.doc.is_empty() {
        format!("{indent}/// The column `{}`.\n", field.wire)
    } else {
        doc(&field.doc, indent)
    }
}

/// The derive attribute of `traits`, with serde's two derives after them under `[code.rust] serde`.
fn derive(traits: &str, serde: bool) -> String {
    if serde {
        format!("#[derive({traits}, ::serde::Serialize, ::serde::Deserialize)]\n")
    } else {
        format!("#[derive({traits})]\n")
    }
}

/// `#[serde(rename = ..)]` on a field named `wire` whose Rust name serde would not spell as
/// `wire` (`self_` for `self`; serde drops the `r#` of a raw name itself); nothing otherwise.
fn serde_rename(wire: &str, serde: bool) -> String {
    if serde && ident(wire).trim_start_matches("r#") != wire {
        format!("    #[serde(rename = {})]\n", string_literal(wire))
    } else {
        String::new()
    }
}

/// `#[allow(non_snake_case)]` before a struct or an impl whose field names the model spells
/// otherwise; nothing when they are all snake_case.
pub(super) fn allow_names(fields: &[Field]) -> String {
    allow_spellings(fields.iter().map(|f| &f.wire)).to_string()
}

fn allow_spellings<'a>(mut names: impl Iterator<Item = &'a String>) -> &'static str {
    if names.all(|name| is_snake(&ident(name))) {
        ""
    } else {
        "#[allow(non_snake_case)] // the model's spelling of a column\n"
    }
}

/// The clippy lints about method names that an accessor named after a column can trip, allowed
/// on the accessors' impl only where a column has such a name.
fn allow_accessor_names(fields: &[Field]) -> String {
    let names: Vec<&str> = fields.iter().map(|f| f.name.as_str()).collect();
    let mut lints = Vec::new();
    if names.contains(&"new") {
        lints.push("clippy::new_ret_no_self");
    }
    if names
        .iter()
        .any(|n| ["into_", "from_", "to_"].iter().any(|p| n.starts_with(p)))
    {
        lints.push("clippy::wrong_self_convention");
    }
    if names
        .iter()
        .any(|n| ["deref", "as_ref", "borrow", "not", "neg", "hash", "default"].contains(n))
    {
        lints.push("clippy::should_implement_trait");
    }
    if lints.is_empty() {
        String::new()
    } else {
        format!(
            "#[allow({})] // accessors are named after the model's columns\n",
            lints.join(", ")
        )
    }
}

/// Whether rustc's `non_snake_case` accepts `name` (a raw prefix aside).
fn is_snake(name: &str) -> bool {
    let name = name.trim_start_matches("r#");
    !name.chars().any(|c| c.is_uppercase())
}

/// Whether rustc's `non_camel_case_types` accepts `name`.
fn is_upper_camel(name: &str) -> bool {
    let trimmed = name.trim_matches('_');
    !trimmed.chars().next().is_some_and(|c| c.is_lowercase())
        && !trimmed.contains("__")
        && !trimmed.contains('_')
}

pub(super) fn field_type(ty: &FieldType) -> String {
    match ty {
        FieldType::Scalar(s) => scalar(*s).to_string(),
        FieldType::Enum(name) | FieldType::Id(name) => name.clone(),
    }
}

/// The type of a function input: a value's, or a slice of rows.
fn input_type(input: &FnInput) -> String {
    match &input.ty {
        InputType::Value(ty) => wrapped_type(field_type(ty), input.wrapped),
        InputType::Rows(name) => format!("&[{name}]"),
    }
}

pub(super) fn scalar(s: Scalar) -> &'static str {
    match s {
        Scalar::Int => "i64",
        Scalar::String => STRING,
        Scalar::Bool => "bool",
        other => other.name(),
    }
}

/// A field name: a keyword is raw (`r#type`), and the keywords a raw identifier cannot be
/// get a trailing `_`.
pub(super) fn ident(name: &str) -> String {
    const NOT_RAW: [&str; 5] = ["self", "Self", "super", "crate", "_"];
    const KEYWORDS: [&str; 46] = [
        "as", "async", "await", "break", "const", "continue", "dyn", "else", "enum", "extern",
        "false", "fn", "for", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut",
        "pub", "ref", "return", "static", "struct", "trait", "true", "type", "unsafe", "use",
        "where", "while", "abstract", "become", "box", "do", "final", "macro", "override", "priv",
        "typeof", "unsized", "virtual", "yield",
    ];
    if NOT_RAW.contains(&name) {
        format!("{name}_")
    } else if KEYWORDS.contains(&name) || name == "try" || name == "gen" {
        format!("r#{name}")
    } else {
        name.to_string()
    }
}

/// A function name: snake_case of the PascalCase name, escaped as [`ident`] escapes a field, and
/// with a trailing `_` where a private function of the module has it.
pub(super) fn fn_ident(pascal: &str) -> String {
    let name = super::snake(pascal);
    if HELPERS.contains(&name.as_str()) {
        return format!("{name}_");
    }
    ident(&name)
}

/// The private functions of the module that are not named after something of the model.
pub(super) const HELPERS: [&str; 40] = [
    "rdra_calculate",
    "rdra_check_stores_in",
    "rdra_commit_tx",
    "conf_abstract",
    "conf_block_on",
    "conf_catch",
    "conf_check_store",
    "conf_commit",
    "conf_compare",
    "conf_count",
    "conf_decimal",
    "conf_message",
    "conf_next",
    "conf_parse",
    "conf_prepare",
    "conf_refused",
    "conf_rows",
    "conf_rows_text",
    "conf_run",
    "conf_seed_row",
    "conf_stop",
    "conf_stored",
    "conf_why",
    "rdra_compare_decimals",
    "rdra_conformance",
    "rdra_decimal",
    "rdra_instant",
    "rdra_is_date",
    "rdra_is_date_time",
    "rdra_is_decimal",
    "rdra_is_digits",
    "rdra_is_base64",
    "rdra_is_email",
    "rdra_is_groups",
    "rdra_is_guid",
    "rdra_is_ulid",
    "rdra_is_uuid",
    "rdra_pbt",
    "rdra_scaled",
    "rdra_sum_decimals",
];

fn comment(line: &str) -> String {
    if line.is_empty() {
        "//\n".to_string()
    } else {
        format!("// {line}\n")
    }
}

pub(super) fn doc(lines: &[String], indent: &str) -> String {
    lines
        .iter()
        .map(|l| one_line(l))
        .filter(|l| !l.is_empty())
        .map(|l| format!("{indent}/// {l}\n"))
        .collect()
}

/// An enum variant: `Self` is the one PascalCase word Rust does not take.
pub(super) fn variant_ident(name: &str) -> String {
    if name == "Self" {
        "Self_".to_string()
    } else {
        name.to_string()
    }
}

/// `#[allow(clippy::too_many_arguments)]` before a function of more arguments than clippy
/// takes: one per row and input the model gives the use case.
pub(super) fn allow_arguments(count: usize, indent: &str) -> String {
    if count > MANY_ARGUMENTS {
        format!("{indent}#[allow(clippy::too_many_arguments)] // one argument per row and input of the use case\n")
    } else {
        String::new()
    }
}

// ── Errors ───────────────────────────────────────────────────────────────────

/// The `Rejected` of a condition.
fn rejected(id: &str, label: &str, site: Option<&str>) -> String {
    format!(
        "Rejected {{ condition: {}, label: {}, site: {} }}",
        string_literal(id),
        string_literal(label),
        site.map_or(format!("{OPTION}::None"), |s| format!(
            "{OPTION}::Some({})",
            string_literal(s)
        ))
    )
}

/// The error types every use case shares, and one `<UseCase>Error` per use case.
fn print_errors(domain: &DomainModel, out: &mut String) {
    // A database's error can hold the values of the row it refused: PostgreSQL's does in its
    // detail, which its `Debug` prints, and in some libraries the `Display` of its source.
    let marked = domain.has_marks();
    let store_derive = if marked {
        "#[derive(Clone)]"
    } else {
        "#[derive(Debug, Clone)]"
    };
    let store_cause = if marked {
        "    /// The store's error. It can hold the values of a row, `@personal` and `@secret` ones too, so\n    /// `Debug` prints its text alone and `source` does not return it: do not log it whole."
    } else {
        "    /// The store's error, which `source` returns."
    };
    let store_debug = if marked {
        format!(
            r#"
impl {FMT}::Debug for StoreFailed {{
    fn fmt(&self, f: &mut {FMT}::Formatter<'_>) -> {FMT}::Result {{
        f.debug_struct("StoreFailed")
            .field("usecase", &self.usecase)
            .field("cause", &::core::format_args!("{{}}", self.cause))
            .finish()
    }}
}}
"#
        )
    } else {
        String::new()
    };
    let store_error = if marked {
        "impl ::std::error::Error for StoreFailed {}".to_string()
    } else {
        format!(
            r#"impl ::std::error::Error for StoreFailed {{
    fn source(&self) -> {OPTION}<&(dyn ::std::error::Error + 'static)> {{
        {OPTION}::Some(&*self.cause)
    }}
}}"#
        )
    };
    out.push_str(&format!(
        r#"/// The rows are in states the use case does not run from, or a store found a row it writes
/// no longer what the result expects when it committed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotEnabled {{
    /// The use case.
    pub usecase: &'static str,
    /// The conditions the states of the rows break, as the dispatcher finds them; none where a
    /// store found a row changed.
    pub conditions: {VEC}<Rejected>,
}}

impl NotEnabled {{
    /// `usecase` does not run from the states of its rows.
    pub const fn new(usecase: &'static str) -> Self {{
        Self {{
            usecase,
            conditions: {VEC}::new(),
        }}
    }}
}}

impl {FMT}::Display for NotEnabled {{
    fn fmt(&self, f: &mut {FMT}::Formatter<'_>) -> {FMT}::Result {{
        write!(f, "{{}} does not run from the states of its rows", self.usecase)?;
        for unmet in &self.conditions {{
            write!(f, "; {{unmet}}")?;
        }}
        {RESULT}::Ok(())
    }}
}}

impl ::std::error::Error for NotEnabled {{}}

/// A row the call names does not exist: the service's load found no row of that id. The
/// generated functions take rows already loaded and never return it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotFound {{
    /// The use case.
    pub usecase: &'static str,
    /// The entity of the row, as the model names it.
    pub entity: &'static str,
    /// The id the call names, as text.
    pub id: {STRING},
}}

impl {FMT}::Display for NotFound {{
    fn fmt(&self, f: &mut {FMT}::Formatter<'_>) -> {FMT}::Result {{
        write!(f, "{{}}: no {{}} row has the id {{}}", self.usecase, self.entity, self.id)
    }}
}}

impl ::std::error::Error for NotFound {{}}

/// The store failed: a lost connection, a constraint the model does not know. It is no answer
/// of the use case, and the generated functions never return it. Two are equal when they
/// carry the same cause.
{store_derive}
pub struct StoreFailed {{
    /// The use case.
    pub usecase: &'static str,
{store_cause}
    pub cause: ::std::sync::Arc<dyn ::std::error::Error + ::core::marker::Send + ::core::marker::Sync + 'static>,
}}

impl StoreFailed {{
    /// The failure of `usecase`'s store with `cause`.
    pub fn new(
        usecase: &'static str,
        cause: impl ::core::convert::Into<::std::boxed::Box<dyn ::std::error::Error + ::core::marker::Send + ::core::marker::Sync + 'static>>,
    ) -> Self {{
        Self {{
            usecase,
            cause: ::std::sync::Arc::from(cause.into()),
        }}
    }}
}}

impl ::core::cmp::PartialEq for StoreFailed {{
    fn eq(&self, other: &Self) -> bool {{
        self.usecase == other.usecase && ::std::sync::Arc::ptr_eq(&self.cause, &other.cause)
    }}
}}

impl ::core::cmp::Eq for StoreFailed {{}}
{store_debug}
impl {FMT}::Display for StoreFailed {{
    fn fmt(&self, f: &mut {FMT}::Formatter<'_>) -> {FMT}::Result {{
        write!(f, "{{}}: the store failed: {{}}", self.usecase, self.cause)
    }}
}}

{store_error}

/// A condition applied to the use case does not hold: the use case does not run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rejected {{
    /// The condition's id.
    pub condition: &'static str,
    /// The condition's label.
    pub label: &'static str,
    /// Where the condition is declared.
    pub site: {OPTION}<&'static str>,
}}

impl {FMT}::Display for Rejected {{
    fn fmt(&self, f: &mut {FMT}::Formatter<'_>) -> {FMT}::Result {{
        write!(f, "the condition {{}} ({{}}) does not hold", self.condition, self.label)
    }}
}}

impl ::std::error::Error for Rejected {{}}

/// The arguments break what the verified model keeps: a child row that does not name the
/// parent passed with it, a row that is not the event's, or a column its state keeps null or
/// present that is not. The caller's rows are wrong; the use case does not run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidArgument {{
    /// The use case.
    pub usecase: &'static str,
    /// What the arguments break.
    pub reason: &'static str,
}}

impl {FMT}::Display for InvalidArgument {{
    fn fmt(&self, f: &mut {FMT}::Formatter<'_>) -> {FMT}::Result {{
        write!(f, "{{}}: {{}}", self.usecase, self.reason)
    }}
}}

impl ::std::error::Error for InvalidArgument {{}}

"#
    ));
    for e in &domain.errors {
        print_error(e, out);
    }
}

/// The cases of `e`: `(variant, payload type, doc)`.
fn error_cases(e: &UseCaseErrorDecl) -> Vec<(&'static str, String)> {
    let mut cases = vec![
        (
            "NotEnabled",
            format!("The rows are in states {} does not run from, or a commit found a row it writes changed.", e.usecase),
        ),
        (
            "NotFound",
            "A row the call names does not exist: the service's load returns it.".to_string(),
        ),
    ];
    if e.rejects {
        cases.push((
            "Rejected",
            format!("A condition applied to {} does not hold.", e.usecase),
        ));
    }
    if e.invalid_argument {
        cases.push((
            "InvalidArgument",
            "The arguments break what the verified model keeps.".to_string(),
        ));
    }
    cases.push((
        "StoreFailed",
        "The store failed: the service's load or commit returns it.".to_string(),
    ));
    cases
}

fn print_error(e: &UseCaseErrorDecl, out: &mut String) {
    let name = &e.name;
    out.push_str(&format!(
        "/// Why {} did not run: what its functions, its dispatcher, and the commit of its result return.\n",
        e.usecase
    ));
    out.push_str("#[derive(Debug, Clone, PartialEq, Eq)]\n");
    out.push_str(&format!("pub enum {name} {{\n"));
    let cases = error_cases(e);
    for (case, text) in &cases {
        out.push_str(&format!("    /// {text}\n    {case}({case}),\n"));
    }
    out.push_str("}\n\n");
    out.push_str(&format!(
        "impl {FMT}::Display for {name} {{\n    fn fmt(&self, f: &mut {FMT}::Formatter<'_>) -> {FMT}::Result {{\n        match self {{\n"
    ));
    for (case, _) in &cases {
        out.push_str(&format!(
            "            Self::{case}(e) => {FMT}::Display::fmt(e, f),\n"
        ));
    }
    out.push_str("        }\n    }\n}\n\n");
    out.push_str(&format!(
        "impl ::std::error::Error for {name} {{\n    fn source(&self) -> {OPTION}<&(dyn ::std::error::Error + 'static)> {{\n        match self {{\n"
    ));
    for (case, _) in &cases {
        out.push_str(&format!(
            "            Self::{case}(e) => {OPTION}::Some(e),\n"
        ));
    }
    out.push_str("        }\n    }\n}\n\n");
    for (case, _) in &cases {
        out.push_str(&format!(
            "impl ::core::convert::From<{case}> for {name} {{\n    fn from(e: {case}) -> Self {{\n        Self::{case}(e)\n    }}\n}}\n\n"
        ));
    }
}

/// The `Err` that returns `InvalidArgument` of `f`'s use case, as an expression.
fn invalid_argument(domain: &DomainModel, f: &FnDecl, reason: &str) -> String {
    let error = domain.error_name(&f.usecase);
    format!(
        "{error}::InvalidArgument(InvalidArgument {{ usecase: {}, reason: {} }})",
        string_literal(&f.usecase),
        string_literal(reason)
    )
}

// ── Use cases ────────────────────────────────────────────────────────────────

/// Whether a value of `ty` is `Copy`: read by value, never cloned.
pub(super) fn is_copy(domain: &DomainModel, ty: &FieldType) -> bool {
    match ty {
        FieldType::Scalar(s) => matches!(s, Scalar::Int | Scalar::Bool),
        FieldType::Enum(_) => true,
        FieldType::Id(name) => domain
            .ids
            .iter()
            .find(|i| i.name == *name)
            .is_some_and(|i| match i.parts.as_slice() {
                [] => matches!(i.repr, Scalar::Int | Scalar::Bool),
                parts => parts.iter().all(|f| is_copy(domain, &f.ty)),
            }),
    }
}

/// `.clone()` after a place of type `ty` that is not `Copy`.
pub(super) fn clone_of(domain: &DomainModel, ty: &FieldType) -> &'static str {
    if is_copy(domain, ty) {
        ""
    } else {
        ".clone()"
    }
}

/// The id type of the run mark type `mark`.
fn mark_id(domain: &DomainModel, mark: &str) -> FieldType {
    FieldType::Id(
        domain
            .marks
            .iter()
            .find(|m| m.name == mark)
            .map_or_else(String::new, |m| m.id_ty.clone()),
    )
}

/// Whether `body` reads the variable `name`: a mention that is no field (`.name`), no field
/// of a struct literal (`name: `), and not inside a string literal.
fn mentions(body: &str, name: &str) -> bool {
    let mut code = String::new();
    let mut in_string = false;
    let mut escaped = false;
    for c in body.chars() {
        if in_string {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_string = false;
            }
            code.push(' ');
        } else {
            if c == '"' {
                in_string = true;
            }
            code.push(c);
        }
    }
    let is_ident = |c: char| c.is_alphanumeric() || c == '_' || c == '#';
    code.match_indices(name).any(|(at, _)| {
        let before = code[..at].chars().next_back();
        let rest = &code[at + name.len()..];
        !before.is_some_and(|c| is_ident(c) || c == '.')
            && !rest.chars().next().is_some_and(is_ident)
            && !(rest.starts_with(": ") || rest.starts_with(":\n"))
    })
}

/// `name` as a parameter: `_name` when `body` does not read it.
fn param_name(name: &str, body: &str) -> String {
    if mentions(body, name) {
        name.to_string()
    } else {
        format!("_{}", name.trim_start_matches("r#"))
    }
}

pub(super) fn print_functions(domain: &DomainModel, serde: bool, out: &mut String) {
    print_events(domain, serde, out);
    if domain.fns.is_empty() {
        // The use cases with no printed function still have their errors (#335).
        if !domain.errors.is_empty() {
            out.push_str("// ── Use cases ──\n\n");
            print_errors(domain, out);
        }
        return;
    }
    print_marks(domain, serde, out);
    out.push_str("// ── Use cases ──\n\n");
    print_errors(domain, out);
    out.push_str("/// What a row a result writes must still be when the write commits, so the store can write\n/// it conditionally and take a write that matches no row as `NotEnabled` (see the obligations).\n");
    out.push_str("#[derive(Debug, Clone, Copy, PartialEq, Eq)]\n");
    out.push_str("pub enum ExpectedSource {\n    /// The row is created: no row has its id.\n    Absent,\n    /// The row exists.\n    Present,\n    /// The row exists, and its `column` holds `value`.\n    In {\n        /// The column, as the row spells it.\n        column: &'static str,\n        /// The value, as the model spells it.\n        value: &'static str,\n    },\n}\n\n");
    if domain.fns.iter().any(|f| f.each.is_some()) {
        out.push_str("/// A row of a list that a call changes.\n#[derive(Debug, Clone, PartialEq, Eq)]\npub struct ChangedRow<R> {\n    /// The row to write.\n    pub row: R,\n    /// What the row must still be when it is written.\n    pub expected: ExpectedSource,\n}\n\n");
    }
    for f in &domain.fns {
        print_result(f, out);
        print_function(domain, f, out);
    }
}

/// The event types: one per event a use case raises or a triggered use case takes.
fn print_events(domain: &DomainModel, serde: bool, out: &mut String) {
    if !domain.events.is_empty() {
        out.push_str("// ── Events ──\n\n");
    }
    for event in &domain.events {
        let mut lines = event.doc.clone();
        if lines.is_empty() {
            lines.push(format!("The event {}.", event.name));
        }
        out.push_str(&doc(&lines, ""));
        if event.fields.is_empty() {
            out.push_str(&derive("Debug, Clone, Copy, PartialEq, Eq", serde));
            out.push_str(&format!("pub struct {};\n\n", event.name));
        } else {
            out.push_str(&derive("Debug, Clone, PartialEq, Eq", serde));
            out.push_str(&format!("pub struct {} {{\n", event.name));
            for field in &event.fields {
                out.push_str(&format!(
                    "    /// The {} row the event was raised on.\n    pub {}: {},\n",
                    field.entity,
                    ident(&field.name),
                    field.id_ty
                ));
            }
            out.push_str("}\n\n");
        }
    }
}

/// The run marks of the use cases split into transactions.
fn print_marks(domain: &DomainModel, serde: bool, out: &mut String) {
    if !domain.marks.is_empty() {
        out.push_str("// ── Run marks of use cases split into transactions ──\n\n");
    }
    for m in &domain.marks {
        out.push_str(&format!(
            "/// The mark step {} of {} leaves on a {} row: the next step takes it. Store it with the row.\n",
            m.step, m.usecase, m.entity
        ));
        out.push_str(&derive("Debug, Clone, PartialEq, Eq", serde));
        out.push_str(&format!(
            "pub struct {} {{\n    /// The id of the marked row.\n    pub id: {},\n}}\n\n",
            m.name, m.id_ty
        ));
    }
}

/// The result type of `f`.
fn print_result(f: &FnDecl, out: &mut String) {
    use super::ir::OutKind;
    use super::snake;
    out.push_str(&format!("/// What `{}` returns.\n", fn_ident(&f.name)));
    out.push_str("#[derive(Debug, Clone, PartialEq, Eq)]\n");
    out.push_str(&format!("pub struct {} {{\n", f.result));
    for o in &f.outputs {
        match &o.kind {
            OutKind::Row { ty, .. } => out.push_str(&format!(
                "    /// The row `{}` to write.\n    pub {}: {ty},\n",
                o.name,
                ident(&o.name)
            )),
            OutKind::Deleted { id: Some(key), .. } => out.push_str(&format!(
                "    /// The id of the row `{}` to delete.\n    pub {}: {},\n",
                o.name,
                ident(&o.name),
                key.ty
            )),
            OutKind::Deleted { id: None, .. } => {}
        }
    }
    for o in &f.outputs {
        out.push_str(&format!(
            "    /// What `{}` must still be when it is written.\n    pub {}: ExpectedSource,\n",
            o.name,
            ident(&o.expected_name())
        ));
    }
    for list in f.each.iter().flat_map(|e| e.lists()) {
        let row = f.row(list.elem);
        out.push_str(&format!(
            "    /// The {} rows the call changes, in the order it was given them.\n    pub {}: ::std::vec::Vec<ChangedRow<{}>>,\n",
            row.entity,
            ident(&list.field),
            row.ty
        ));
    }
    for m in &f.marks_out {
        out.push_str(&format!(
            "    /// The run mark to store for the next step.\n    pub {}: {},\n",
            ident(&m.name),
            m.ty
        ));
    }
    for event in &f.raises {
        out.push_str(&format!(
            "    /// The event raised.\n    pub {}: {},\n",
            ident(&snake(&event.ty)),
            event.ty
        ));
    }
    for (m, field) in f.marks_ended() {
        out.push_str(&format!(
            "    /// The run mark the step took and ends: delete it in the same transaction.\n    pub {}: {},\n",
            ident(&field),
            m.ty
        ));
    }
    out.push_str("}\n\n");
}

/// The name of a closure's parameter: `name`, or another where the body reads a row or an input
/// of that name.
fn closure_param(name: &str, body: &str) -> String {
    let mut words = body.split(|c: char| !c.is_alphanumeric() && c != '_');
    match words.any(|word| word == name) {
        true => format!("rdra_{name}"),
        false => name.to_string(),
    }
}

/// The number `l`, which returns the error `invalid` where it does not fit.
fn local_value(
    l: &Local,
    // A row's column: a place expression.
    read: &dyn Fn(usize, &Field) -> String,
    // An input's name, and whether it is wrapped.
    input: &dyn Fn(usize) -> (String, bool),
    invalid: &str,
) -> String {
    let whole = l.is_whole();
    let mut present = Vec::new();
    let mut side = |o: &Operand, some: &str| {
        let (at, wrapped) = match o {
            Operand::Field { row, field } => (read(*row, field), field.wrapped),
            Operand::Input { input: i, .. } | Operand::Choice { input: i, .. } => input(*i),
            Operand::Local { name, .. } => (ident(name), false),
            Operand::Sum { .. } => unreachable!("a local reads a sum by its parts"),
            Operand::Number { n, .. } if whole => return n.to_string(),
            Operand::Number { n, .. } => return format!("\"{n}\""),
        };
        let of = if o.nullable() {
            present.push((
                some.to_string(),
                option_ref(at.trim_start_matches('*'), wrapped),
            ));
            some.to_string()
        } else {
            by_ref(&value(&at, wrapped))
        };
        match (o.scalar(), of.strip_prefix('&')) {
            (Some(Scalar::Int), Some(place)) if whole => place.to_string(),
            (Some(Scalar::Int), None) if whole => format!("*{of}"),
            (Some(Scalar::Int), place) => format!("&{}.to_string()", place.unwrap_or(&of)),
            (_, place) => format!("&{}.0", place.unwrap_or(&of)),
        }
    };
    let (left, right) = (side(&l.left, "rdra_left"), side(&l.right, "rdra_right"));
    let digits = |n: Option<u32>| match n {
        Some(n) => format!("{OPTION}::Some({n})"),
        None => format!("{OPTION}::None"),
    };
    let calculated = format!(
        "self::rdra_calculate({left}, '{}', {right}, {}, {})",
        l.op.as_str(),
        digits(l.precision),
        digits(l.scale)
    );
    let value = match l.ty {
        _ if whole => {
            let op = match l.op {
                ArithOp::Add => "checked_add",
                ArithOp::Sub => "checked_sub",
                ArithOp::Mul => "checked_mul",
            };
            format!("i64::{op}({left}, {right})")
        }
        Scalar::Int => format!("{calculated}.and_then(|text| text.parse::<i64>().ok())"),
        ty => format!("{calculated}.map({})", ty.name()),
    };
    let value = format!("{value}.ok_or({invalid})?");
    let some = match present.as_slice() {
        [] => return value,
        [(name, of)] => format!("{OPTION}::Some({name}) = {of}"),
        both => {
            let names = both
                .iter()
                .map(|(name, _)| format!("{OPTION}::Some({name})"));
            let of = both.iter().map(|(_, of)| of.as_str());
            format!(
                "({}) = ({})",
                names.collect::<Vec<_>>().join(", "),
                of.collect::<Vec<_>>().join(", ")
            )
        }
    };
    format!("if let {some} {{ {OPTION}::Some({value}) }} else {{ {OPTION}::None }}")
}

/// The `let` of the date `d`, which returns the error `invalid` where it leaves the years a date
/// holds.
fn print_date(
    d: &DateLocal,
    read: &dyn Fn(usize, &Field) -> String,
    input: &dyn Fn(usize) -> (String, bool),
    test: &dyn Fn(&Expr) -> String,
    invalid: &str,
    out: &mut String,
) {
    let name = ident(&d.name);
    let ty = match d.nullable {
        true => format!("{OPTION}<{}>", d.ty.name()),
        false => d.ty.name().to_string(),
    };
    let moves = d.moves();
    // Each branch gives `Some` of the date, or `None` where it leaves the years.
    let some = |v: String| match moves {
        true => format!("{OPTION}::Some({v})"),
        false => v,
    };
    let moved = |of: &str, minutes: i64| {
        let of = of.trim_start_matches('&');
        match (minutes, d.nullable) {
            (0, false) => some(format!("{of}.clone()")),
            (0, true) => some(format!("{OPTION}::Some({of}.clone())")),
            (_, false) => format!("self::rdra_moved(&{of}.0, {minutes})"),
            (_, true) => format!("self::rdra_moved(&{of}.0, {minutes}).map({OPTION}::Some)"),
        }
    };
    let value_of = |line: &DateLine| {
        let null = || some(format!("{OPTION}::None"));
        let Some(base) = &line.base else {
            return null();
        };
        let (at, wrapped) = match base {
            Operand::Field { row, field } => (read(*row, field), field.wrapped),
            Operand::Input { input: i, .. } => input(*i),
            Operand::Local { name, .. } => (ident(name), false),
            _ => unreachable!("a date starts from a date"),
        };
        if base.nullable() {
            return format!(
                "{}.map_or({}, |date| {})",
                option_ref(at.trim_start_matches('*'), wrapped),
                null(),
                moved("date", line.minutes)
            );
        }
        moved(&by_ref(&value(&at, wrapped)), line.minutes)
    };
    let of = match moves {
        true => format!("{OPTION}<{ty}>"),
        false => ty,
    };
    out.push_str(&format!("    let {name}: {of} = "));
    for line in &d.lines {
        let v = value_of(line);
        match &line.when {
            Some(when) => out.push_str(&format!("if {} {{\n        {v}\n    }} else ", test(when))),
            None if d.lines.len() > 1 => out.push_str(&format!("{{\n        {v}\n    }}")),
            None => out.push_str(&v),
        }
    }
    out.push_str(";\n");
    if moves {
        out.push_str(&format!(
            "    let {OPTION}::Some({name}) = {name} else {{\n        return {RESULT}::Err({invalid});\n    }};\n"
        ));
    }
}

/// The function `f`: its checks, conditions, and the result it builds.
fn print_function(domain: &DomainModel, f: &FnDecl, out: &mut String) {
    use super::ir::{Adapt, ArgCheck, Assigned, OutKind};
    use super::snake;
    let error = domain.error_name(&f.usecase);
    let row = |r: usize| ident(&f.row(r).name);
    // A column of a row, and a copy of it.
    let read = |r: usize, field: &Field| {
        let name = ident(&field.name);
        if f.row(r).any_state {
            format!("*{}.{name}()", row(r))
        } else {
            format!("{}.{name}", row(r))
        }
    };
    let copied = |r: usize, field: &Field| {
        let place = read(r, field);
        match clone_of(domain, &field.ty) {
            "" => place,
            clone => format!("{}{clone}", place.trim_start_matches('*')),
        }
    };
    let input = |i: usize| ident(&f.inputs[i].name);
    let compared_input = |i: usize| (input(i), f.inputs[i].wrapped);
    let invalid = |reason: &str| invalid_argument(domain, f, reason);
    let mut body = String::new();
    for check in &f.checks {
        let (test, message) = match check {
            ArgCheck::Link {
                child,
                child_field,
                parent,
                parent_field,
                message,
            } => {
                let (c, p) = (read(*child, child_field), read(*parent, parent_field));
                let differs = if child_field.nullable {
                    format!(
                        "{} != {OPTION}::Some({})",
                        option_ref(&c, child_field.wrapped),
                        by_ref(&value(&p, parent_field.wrapped))
                    )
                } else {
                    format!(
                        "{} != {}",
                        value(&c, child_field.wrapped),
                        value(&p, parent_field.wrapped)
                    )
                };
                (differs, message)
            }
            ArgCheck::EventRow {
                row: r,
                key,
                event_field,
                message,
            } => {
                let ev = f
                    .event_in
                    .as_ref()
                    .map_or_else(String::new, |e| ident(&e.name));
                (
                    key_differs(
                        key,
                        |f| read(*r, f),
                        &format!("{ev}.{}", ident(event_field)),
                    ),
                    message,
                )
            }
            ArgCheck::MarkRow {
                row: r,
                key,
                mark,
                message,
            } => (
                key_differs(
                    key,
                    |f| read(*r, f),
                    &format!("{}.id", ident(&f.marks_in[*mark].name)),
                ),
                message,
            ),
            ArgCheck::MustBeNull {
                row: r,
                field,
                message,
            } => (
                format!("{}.{}.is_some()", row(*r), ident(&field.name)),
                message,
            ),
        };
        body.push_str(&format!(
            "    if {test} {{\n        return {RESULT}::Err({});\n    }}\n",
            invalid(message)
        ));
    }
    for d in &f.distinct {
        let (a, b) = d.rows;
        let same = (d.key.parts.iter())
            .map(|f| format!("{} == {}", read(a, f), read(b, f)))
            .collect::<Vec<_>>();
        body.push_str(&format!(
            "    // One row cannot be both.\n    if {} {{\n        return {RESULT}::Err({error}::NotEnabled(NotEnabled::new({})));\n    }}\n",
            same.join(" && "),
            string_literal(&f.usecase)
        ));
    }
    // The name of the list that holds the changed rows of `list`.
    let out_rows = |list: &ChangedRows| ident(&format!("out_{}", list.field));
    let total = |t: &EachTotal, elem: usize, rows: &str| {
        let amount = value(&read(elem, &t.amount), t.amount.wrapped);
        format!(
            "let {} = {rows}.iter().fold(0_i64, |rdra_sum, {}| rdra_sum.saturating_add({amount}));\n",
            ident(&t.name),
            row(elem)
        )
    };
    if let Some(each) = &f.each {
        let (elem, rows) = (each.rows.elem, input(each.rows.input));
        body.push_str(&format!(
            "    // The rows the call changes.\n    let rdra_matching: ::std::vec::Vec<&{}> = {rows}.iter().filter(|{}| {}).collect();\n",
            f.row(elem).ty,
            row(elem),
            expr(&each.matches, &row, &compared_input)
        ));
        for t in &each.totals {
            body.push_str(&format!("    {}", total(t, elem, "rdra_matching")));
        }
    }
    let refused = |c: &CondGuard| {
        format!(
            "return {RESULT}::Err({error}::Rejected(Rejected {{\n            condition: {},\n            label: {},\n            site: {},\n        }}));",
            string_literal(&c.id),
            string_literal(&c.label),
            c.site.as_ref().map_or(format!("{OPTION}::None"), |s| format!("{OPTION}::Some({})", string_literal(s)))
        )
    };
    for step in f.steps() {
        let c = match step {
            Step::Condition(c) => c,
            Step::Local(l) => {
                let value = local_value(l, &read, &compared_input, &invalid(&l.message));
                body.push_str(&format!("    let {} = {value};\n", ident(&l.name)));
                continue;
            }
            Step::Date(d) => {
                let test = |e: &Expr| expr(e, &row, &compared_input);
                let invalid = invalid(&d.message);
                print_date(d, &read, &compared_input, &test, &invalid, &mut body);
                continue;
            }
        };
        body.push_str(&format!(
            "    if {} {{\n        {}\n    }}\n",
            expr(&c.expr.fails(), &row, &compared_input),
            refused(c)
        ));
    }
    if let Some(each) = &f.each {
        let changed = |list: &ChangedRows, indent: &str| {
            let (name, ty) = (row(list.elem), &f.row(list.elem).ty);
            let fields: String = (list.writes.iter())
                .map(|(target, a)| {
                    let v = changed_value(domain, f, target, a);
                    format!("{}, ", init(&ident(&target.name), &v))
                })
                .collect();
            let expected = match domain
                .sums
                .iter()
                .find(|s| s.entity == f.row(list.elem).entity)
            {
                Some(sum) => format!(
                    "ExpectedSource::In {{ column: {}, value: {name}.{}.as_str() }}",
                    string_literal(&sum.tag.wire),
                    ident(&sum.tag.wire)
                ),
                None => "ExpectedSource::Present".to_string(),
            };
            format!(
                "{indent}{}.push(ChangedRow {{\n{indent}    row: {ty} {{ {fields}..{name}.clone() }},\n{indent}    expected: {expected},\n{indent}}});\n",
                out_rows(list)
            )
        };
        for n in &each.named {
            let (elem, rows) = (n.rows.elem, input(n.rows.input));
            body.push_str(&format!(
                "    let mut {} = ::std::vec::Vec::new();\n    for {} in {rows} {{\n        let rdra_naming: ::std::vec::Vec<&{}> = rdra_matching.iter().copied().filter(|{}| {}).collect();\n        if rdra_naming.is_empty() {{\n            continue;\n        }}\n",
                out_rows(&n.rows),
                row(elem),
                f.row(each.rows.elem).ty,
                row(each.rows.elem),
                expr(&n.key, &row, &compared_input)
            ));
            for t in &n.totals {
                body.push_str(&format!(
                    "        {}",
                    total(t, each.rows.elem, "rdra_naming")
                ));
            }
            for c in &n.conditions {
                body.push_str(&format!(
                    "        if {} {{\n            {}\n        }}\n",
                    expr(&c.expr.fails(), &row, &compared_input),
                    refused(c).replace('\n', "\n    ")
                ));
            }
            body.push_str(&changed(&n.rows, "        "));
            body.push_str("    }\n");
        }
        body.push_str(&format!(
            "    let mut {} = ::std::vec::Vec::with_capacity(rdra_matching.len());\n    for {} in rdra_matching {{\n{}    }}\n",
            out_rows(&each.rows),
            row(each.rows.elem),
            changed(&each.rows, "        ")
        ));
    }
    let part = |s: &super::ir::MarkSource| match s {
        super::ir::MarkSource::Row { row: r, field } => copied(*r, field),
        super::ir::MarkSource::Input(i) => {
            let clone = match &f.inputs[*i].ty {
                InputType::Value(ty) => clone_of(domain, ty),
                InputType::Rows(_) => ".clone()",
            };
            format!("{}{clone}", input(*i))
        }
        super::ir::MarkSource::Mark(k) => {
            let m = &f.marks_in[*k];
            format!(
                "{}.id{}",
                ident(&m.name),
                clone_of(domain, &mark_id(domain, &m.ty))
            )
        }
        super::ir::MarkSource::Lit { lit, ty } => lit_rust(domain, lit, ty),
        super::ir::MarkSource::Key { .. } => unreachable!("a column of a key is no key"),
    };
    let source = |s: &super::ir::MarkSource| match s {
        super::ir::MarkSource::Key { ty, parts } => {
            let parts: Vec<String> = parts
                .iter()
                .map(|(f, s)| init(&ident(&f.wire), &part(s)))
                .collect();
            format!("{ty} {{ {} }}", parts.join(", "))
        }
        one => part(one),
    };
    // The marks first: the result below moves the rows' fields.
    for m in &f.marks_out {
        body.push_str(&format!(
            "    let out_{} = {} {{ id: {} }};\n",
            m.name,
            m.ty,
            source(&m.source)
        ));
    }
    for event in &f.raises {
        let parts: Vec<String> = event
            .ids
            .iter()
            .map(|(field, s)| init(&ident(&field.name), &source(s)))
            .collect();
        let value = if parts.is_empty() {
            event.ty.clone()
        } else {
            format!("{} {{ {} }}", event.ty, parts.join(", "))
        };
        body.push_str(&format!("    let out_{} = {value};\n", snake(&event.ty)));
    }
    // The derived columns too: their expressions read the rows the result moves.
    let derived = |o: &str, field: &str| ident(&format!("derived_{o}_{field}"));
    for o in &f.outputs {
        let OutKind::Row { fields, .. } = &o.kind else {
            continue;
        };
        for (target, assigned) in fields {
            if let Assigned::Derived { expr: e, fails, .. } = assigned {
                let test = |e| expr(e, &row, &compared_input);
                let v = match fails {
                    Some(fails) => format!(
                        "if {} {{ {OPTION}::Some(true) }} else if {} {{ {OPTION}::Some(false) }} else {{ {OPTION}::None }}",
                        test(e),
                        test(fails)
                    ),
                    None => test(e),
                };
                let name = derived(&o.name, &target.name);
                body.push_str(&format!("    let {name} = {v};\n"));
                if target.wrapped {
                    let v = rewrap(name.clone(), fails.is_some(), false, true);
                    body.push_str(&format!("    let {name} = {v};\n"));
                }
            }
        }
    }
    // How many fields of the result still take each input and each row's field: the last one
    // moves it.
    let mut uses = vec![0_usize; f.inputs.len()];
    let mut field_uses: BTreeMap<(usize, String), usize> = BTreeMap::new();
    for o in &f.outputs {
        let OutKind::Row { fields, .. } = &o.kind else {
            continue;
        };
        for (_, assigned) in fields {
            match assigned {
                Assigned::Input { input, .. } => uses[*input] += 1,
                Assigned::From { row, field, .. } | Assigned::ParentId { row, field, .. } => {
                    *field_uses.entry((*row, field.wire.clone())).or_default() += 1;
                }
                _ => {}
            }
        }
    }
    let mut result = format!("{} {{\n", f.result);
    for o in &f.outputs {
        match &o.kind {
            OutKind::Row { ty, fields, .. } => {
                result.push_str(&format!("        {}: {ty} {{\n", ident(&o.name)));
                for (target, assigned) in fields {
                    let mut last_use = |row: usize, field: &Field| {
                        let left = field_uses.get_mut(&(row, field.wire.clone()));
                        left.is_none_or(|left| {
                            *left -= 1;
                            *left == 0
                        })
                    };
                    let wrap = |v: String, w: bool| {
                        if w {
                            format!("{OPTION}::Some({v})")
                        } else {
                            v
                        }
                    };
                    let v = match assigned {
                        Assigned::From {
                            row: r,
                            field,
                            adapt,
                        } => {
                            let clone = match last_use(*r, field) {
                                true => "",
                                false => clone_of(domain, &field.ty),
                            };
                            let read = format!("{}.{}{clone}", row(*r), ident(&field.name));
                            let (from, to) = (field.wrapped, target.wrapped);
                            match adapt {
                                Adapt::Same => rewrap(read, field.nullable, from, to),
                                Adapt::Wrap => {
                                    format!("{OPTION}::Some({})", rewrap(read, false, from, to))
                                }
                                Adapt::Unwrap(message) => {
                                    let read = format!("{read}.ok_or({})?", invalid(message));
                                    rewrap(read, false, from, to)
                                }
                                Adapt::AbsentNull => format!("{OPTION}::None"),
                            }
                        }
                        Assigned::Lit { lit, wrap: w } => {
                            let v = lit_rust(domain, lit, &target.ty);
                            wrap(rewrap(v, false, false, target.wrapped), *w)
                        }
                        Assigned::Input { input: i, wrap: w } => {
                            let from = &f.inputs[*i];
                            uses[*i] -= 1;
                            let copied = match &from.ty {
                                InputType::Value(ty) if uses[*i] > 0 => clone_of(domain, ty),
                                _ => "",
                            };
                            let v = format!("{}{copied}", input(*i));
                            let v = rewrap(v, from.nullable, from.wrapped, target.wrapped);
                            wrap(v, *w)
                        }
                        Assigned::Sum { row: r, field, k } => {
                            let read = format!("{}.{}", row(*r), ident(&field.name));
                            let v = format!(
                                "i64::saturating_add({}, {k})",
                                value(&read, field.wrapped)
                            );
                            rewrap(v, false, false, target.wrapped)
                        }
                        Assigned::SumOf {
                            base,
                            amount,
                            minus,
                        } => {
                            let read = |r: usize, field: &Field| {
                                let place = format!("{}.{}", row(r), ident(&field.name));
                                value(&place, field.wrapped)
                            };
                            let by = |amount: &Amount| match amount {
                                Amount::Field { row, field } => read(*row, field),
                                Amount::Input(i) => value(&input(*i), f.inputs[*i].wrapped),
                                Amount::Number(n) => n.to_string(),
                                Amount::Local(name) => ident(name),
                            };
                            let v = super::ir::sum_text(
                                &by(base),
                                &by(amount),
                                *minus,
                                super::Lang::Rust,
                            );
                            rewrap(v, false, false, target.wrapped)
                        }
                        Assigned::ParentId {
                            row: r,
                            field,
                            wrap: w,
                        } => {
                            last_use(*r, field);
                            let v = rewrap(
                                copied(*r, field),
                                field.nullable,
                                field.wrapped,
                                target.wrapped,
                            );
                            wrap(v, *w)
                        }
                        Assigned::Switch {
                            row: r,
                            field,
                            enum_ty,
                            arms,
                        } => {
                            let mut v = format!("match {}.{} {{ ", row(*r), ident(&field.name));
                            for (from, to) in arms {
                                v.push_str(&format!(
                                    "{enum_ty}::{} => {enum_ty}::{}, ",
                                    variant_ident(&from.ident),
                                    variant_ident(&to.ident)
                                ));
                            }
                            let all = domain
                                .enums
                                .iter()
                                .find(|e| e.name == *enum_ty)
                                .map_or(0, |e| e.values.len());
                            if arms.len() < all {
                                v.push_str(&format!(
                                    "_ => return {RESULT}::Err({}), ",
                                    invalid(&format!(
                                        "{} is in no state {} moves it from",
                                        field.wire, f.usecase
                                    ))
                                ));
                            }
                            v.push('}');
                            v
                        }
                        Assigned::EventId { field, wrap: w, .. } => {
                            let ev = f.event_in.as_ref();
                            let id_ty = ev
                                .and_then(|ev| domain.events.iter().find(|e| e.name == ev.ty))
                                .and_then(|e| e.fields.iter().find(|x| x.name == *field))
                                .map_or_else(String::new, |x| x.id_ty.clone());
                            wrap(
                                format!(
                                    "{}.{}{}",
                                    ev.map_or_else(String::new, |e| ident(&e.name)),
                                    ident(field),
                                    clone_of(domain, &FieldType::Id(id_ty))
                                ),
                                *w,
                            )
                        }
                        Assigned::MarkId { mark, wrap: w } => {
                            let m = &f.marks_in[*mark];
                            wrap(
                                format!(
                                    "{}.id{}",
                                    ident(&m.name),
                                    clone_of(domain, &mark_id(domain, &m.ty))
                                ),
                                *w,
                            )
                        }
                        Assigned::Null => format!("{OPTION}::None"),
                        Assigned::Derived { fails, wrap: w, .. } => {
                            wrap(derived(&o.name, &target.name), *w && fails.is_none())
                        }
                        Assigned::Local {
                            name,
                            nullable,
                            wrap: w,
                        } => {
                            // Every use but the one of a number that has no other takes a copy.
                            let copied = match super::ir::copies_local(f, name) {
                                true => ".clone()",
                                false => "",
                            };
                            let v = format!("{}{copied}", ident(name));
                            let v = rewrap(v, *nullable, false, target.wrapped);
                            wrap(v, *w)
                        }
                    };
                    result.push_str(&format!(
                        "            {},\n",
                        init(&ident(&target.name), &v)
                    ));
                }
                result.push_str("        },\n");
            }
            OutKind::Deleted {
                row: r,
                id: Some(key),
            } => {
                result.push_str(&format!(
                    "        {}: {},\n",
                    ident(&o.name),
                    key_of(key, |f| format!("{}.{}", row(*r), ident(&f.name)))
                ));
            }
            OutKind::Deleted { id: None, .. } => {}
        }
    }
    for o in &f.outputs {
        let expected = match f.expected(o) {
            super::ir::Expected::Absent => "ExpectedSource::Absent".to_string(),
            super::ir::Expected::Present => "ExpectedSource::Present".to_string(),
            super::ir::Expected::In { column, value } => format!(
                "ExpectedSource::In {{ column: {}, value: {} }}",
                string_literal(&column),
                string_literal(&value)
            ),
        };
        result.push_str(&format!(
            "        {}: {expected},\n",
            ident(&o.expected_name())
        ));
    }
    for list in f.each.iter().flat_map(|e| e.lists()) {
        result.push_str(&format!(
            "        {}: {},\n",
            ident(&list.field),
            out_rows(list)
        ));
    }
    for m in &f.marks_out {
        result.push_str(&format!("        {}: out_{},\n", ident(&m.name), m.name));
    }
    for event in &f.raises {
        result.push_str(&format!(
            "        {}: out_{},\n",
            ident(&snake(&event.ty)),
            snake(&event.ty)
        ));
    }
    for (m, field) in f.marks_ended() {
        result.push_str(&format!(
            "        {},\n",
            init(&ident(&field), &ident(&m.name))
        ));
    }
    result.push_str("    }");
    body.push_str(&format!("    {RESULT}::Ok({result})\n"));

    let mut params: Vec<String> = f
        .rows
        .iter()
        .map(|r| format!("{}: {}", param_name(&ident(&r.name), &body), r.ty))
        .collect();
    for m in &f.marks_in {
        params.push(format!("{}: {}", param_name(&ident(&m.name), &body), m.ty));
    }
    if let Some(ev) = &f.event_in {
        params.push(format!(
            "{}: {}",
            param_name(&ident(&ev.name), &body),
            ev.ty
        ));
    }
    for i in &f.inputs {
        let ty = input_type(i);
        let ty = if i.nullable {
            format!("{OPTION}<{ty}>")
        } else {
            ty
        };
        params.push(format!("{}: {ty}", param_name(&ident(&i.name), &body)));
    }

    let mut lines = f.doc.clone();
    if lines.is_empty() {
        lines.push(format!("Runs {}.", f.usecase));
    }
    for c in f.all_conditions() {
        lines.push(format!(
            "Requires the condition {} ({}){}.",
            c.id,
            one_line(&c.label),
            c.site
                .as_ref()
                .map(|s| format!(" at {s}"))
                .unwrap_or_default()
        ));
    }
    let mut errors = Vec::new();
    if f.all_conditions().next().is_some() {
        errors.push("`Rejected` when a condition does not hold");
    }
    if domain.invalid_argument_possible(f) {
        errors.push("`InvalidArgument` when the arguments break what the model keeps");
    }
    if !errors.is_empty() {
        lines.push(String::new());
        lines.push("# Errors".to_string());
        lines.push(String::new());
        lines.push(format!("{}.", errors.join("; ")));
    }
    out.push_str(&doc_block(&lines, ""));
    out.push_str(&allow_arguments(params.len(), ""));
    out.push_str(&format!(
        "pub fn {}({}) -> {RESULT}<{}, {error}> {{\n{body}}}\n\n",
        fn_ident(&f.name),
        params.join(", "),
        f.result,
    ));
}

/// What `assigned` writes to the column `target` of a row of a list, which the function reads by
/// reference.
fn changed_value(domain: &DomainModel, f: &FnDecl, target: &Field, assigned: &Assigned) -> String {
    let place =
        |r: usize, field: &Field| format!("{}.{}", ident(&f.row(r).name), ident(&field.name));
    let number = |amount: &Amount| match amount {
        Amount::Field { row, field } => value(&place(*row, field), field.wrapped),
        Amount::Input(i) => value(&ident(&f.inputs[*i].name), f.inputs[*i].wrapped),
        Amount::Number(n) => n.to_string(),
        Amount::Local(name) => ident(name),
    };
    let (v, wrap, nullable, wrapped) = match assigned {
        Assigned::Lit { lit, wrap } => (lit_rust(domain, lit, &target.ty), *wrap, false, false),
        Assigned::Null => return format!("{OPTION}::None"),
        Assigned::Input { input, wrap } => {
            let from = &f.inputs[*input];
            let v = format!("{}{}", ident(&from.name), clone_of(domain, &target.ty));
            (v, *wrap, from.nullable, from.wrapped)
        }
        Assigned::Sum { row, field, k } => {
            let v = number(&Amount::Field {
                row: *row,
                field: field.clone(),
            });
            (
                format!("i64::saturating_add({v}, {k})"),
                false,
                false,
                false,
            )
        }
        Assigned::SumOf {
            base,
            amount,
            minus,
        } => {
            let lang = super::Lang::Rust;
            let v = super::ir::sum_text(&number(base), &number(amount), *minus, lang);
            (v, false, false, false)
        }
        Assigned::Switch {
            row,
            field,
            enum_ty,
            arms,
        } => {
            let arms: String = (arms.iter())
                .map(|(from, to)| {
                    let case = |v: &super::ir::EnumValue| variant_ident(&v.ident);
                    format!("{enum_ty}::{} => {enum_ty}::{}, ", case(from), case(to))
                })
                .collect();
            // A matching row holds one of them.
            let v = format!(
                "match {0} {{ {arms}rdra_other => rdra_other }}",
                place(*row, field)
            );
            (v, false, false, false)
        }
        Assigned::Local {
            name,
            nullable,
            wrap,
        } => (format!("{}.clone()", ident(name)), *wrap, *nullable, false),
        other => unreachable!("a row of a list takes no {other:?}"),
    };
    let v = rewrap(v, nullable, wrapped, target.wrapped);
    match wrap {
        true => format!("{OPTION}::Some({v})"),
        false => v,
    }
}

/// A field of a struct literal: `name: value`, or `name` alone when the value is a variable of
/// that name.
fn init(name: &str, value: &str) -> String {
    if name == value {
        name.to_string()
    } else {
        format!("{name}: {value}")
    }
}

/// Doc lines with blank lines kept, as paragraph breaks.
fn doc_block(lines: &[String], indent: &str) -> String {
    lines
        .iter()
        .map(|l| {
            let l = one_line(l);
            if l.is_empty() {
                format!("{indent}///\n")
            } else {
                format!("{indent}/// {l}\n")
            }
        })
        .collect()
}

/// A literal of the model, of the type `ty` of the field it is written to.
fn lit_rust(domain: &DomainModel, lit: &super::ir::Lit, ty: &FieldType) -> String {
    match (lit, ty) {
        (super::ir::Lit::Enum { ty, value }, _) => {
            format!("{ty}::{}", variant_ident(&value.ident))
        }
        (super::ir::Lit::Bool(b), _) => b.to_string(),
        (super::ir::Lit::Int(n), FieldType::Id(id)) => {
            format!("{id}({})", number_rust(*n, domain.id_repr(id)))
        }
        (super::ir::Lit::Int(n), FieldType::Scalar(s)) => number_rust(*n, *s),
        (super::ir::Lit::Int(n), _) => n.to_string(),
    }
}

/// The number `n` as a value of `ty`: the module makes a text scalar directly, as its parser would.
fn number_rust(n: i64, ty: Scalar) -> String {
    match ty {
        Scalar::Money | Scalar::Decimal => format!("{}({STRING}::from(\"{n}\"))", ty.name()),
        _ => n.to_string(),
    }
}

fn expr(
    e: &super::ir::Expr,
    row: &dyn Fn(usize) -> String,
    // An input's name, and whether it is wrapped.
    input: &dyn Fn(usize) -> (String, bool),
) -> String {
    use super::ir::{CmpOp, Expr, Operand, TimeOperand};
    let go = |e: &Expr| expr(e, row, input);
    let place = |r: &usize, field: &Field| format!("{}.{}", row(*r), ident(&field.name));
    let read = |r: &usize, field: &Field| value(&place(r, field), field.wrapped);
    let given = |i: &usize| {
        let (name, wrapped) = input(*i);
        value(&name, wrapped)
    };
    // What a side of a sum holds.
    let held = |amount: &Amount| match amount {
        Amount::Field { row, field } => read(row, field),
        Amount::Input(i) => given(i),
        Amount::Number(n) => n.to_string(),
        Amount::Local(name) => ident(name),
    };
    // The place of the one value a condition holds to a limit, and whether it is wrapped.
    let one = |o: &Operand| match o {
        Operand::Field { row: r, field } => (place(r, field), field.wrapped),
        Operand::Input { input: i, .. } | Operand::Choice { input: i, .. } => input(*i),
        Operand::Local { name, .. } => (ident(name), false),
        Operand::Sum {
            base,
            amount,
            minus,
        } => {
            let sum = super::ir::sum_text(&held(base), &held(amount), *minus, super::Lang::Rust);
            (sum, false)
        }
        Operand::Number { .. } => unreachable!("a limit is on a column's value"),
    };
    match e {
        Expr::True => "true".to_string(),
        Expr::False => "false".to_string(),
        Expr::Not(inner) => format!("!({})", go(inner)),
        Expr::And(items) if items.is_empty() => "true".to_string(),
        Expr::Or(items) if items.is_empty() => "false".to_string(),
        Expr::And(items) => items
            .iter()
            .map(|i| format!("({})", go(i)))
            .collect::<Vec<_>>()
            .join(" && "),
        Expr::Or(items) => items
            .iter()
            .map(|i| format!("({})", go(i)))
            .collect::<Vec<_>>()
            .join(" || "),
        Expr::IsNull { row: r, field } => format!("{}.is_none()", place(r, field)),
        Expr::EnumEq {
            row: r,
            field,
            value,
        } if field.nullable => {
            let v = format!("{}::{}", field.enum_ty(), variant_ident(&value.ident));
            some_cmp(&place(r, field), field.wrapped, "==", &v)
        }
        Expr::EnumEq {
            row: r,
            field,
            value,
        } => format!(
            "{} == {}::{}",
            read(r, field),
            field.enum_ty(),
            variant_ident(&value.ident)
        ),
        // Null satisfies no comparison (#359): a nullable field equals only a present value.
        Expr::BoolEq {
            row: r,
            field,
            value,
        } if field.nullable => some_cmp(&place(r, field), field.wrapped, "==", &value.to_string()),
        Expr::BoolEq {
            row: r,
            field,
            value,
        } => {
            if *value {
                read(r, field)
            } else {
                format!("!{}", read(r, field))
            }
        }
        Expr::IntCmp {
            row: r,
            field,
            op,
            value,
        } => match (field.nullable, op) {
            (false, _) => format!("{} {} {value}", read(r, field), op.symbol()),
            (true, CmpOp::Eq | CmpOp::Ne) => some_cmp(
                &place(r, field),
                field.wrapped,
                op.symbol(),
                &value.to_string(),
            ),
            (true, _) if field.wrapped => format!(
                "{}.is_some_and(|n| *n {} {value})",
                option_ref(&place(r, field), true),
                op.symbol()
            ),
            (true, _) => format!(
                "{}.is_some_and(|n| n {} {value})",
                place(r, field),
                op.symbol()
            ),
        },
        Expr::Ceiling {
            row: r,
            field,
            k,
            ceiling,
        } => ceiling.holds(&read(r, field), *k, super::Lang::Rust),
        Expr::Amount {
            base,
            base_signed,
            amount,
            signed,
            ceiling,
        } => super::ir::amount_fits(
            (&held(amount), *signed),
            (&held(base), *base_signed),
            ceiling,
            super::Lang::Rust,
        ),
        Expr::ValueCeiling { value: of, ceiling } => {
            let (name, wrapped) = one(of);
            let top = ceiling.name(super::Lang::Rust);
            match (of.scalar(), of.nullable()) {
                (Some(ty @ (Scalar::Money | Scalar::Decimal)), nullable) => {
                    let ty = ty.name();
                    let within = |x: &str| {
                        format!(
                            "({ty}({STRING}::from(\"0\"))..={ty}(::std::string::ToString::to_string(&{top}))).contains({x})"
                        )
                    };
                    match nullable {
                        true => format!(
                            "{}.is_none_or(|n| {})",
                            option_ref(&name, wrapped),
                            within("n")
                        ),
                        false => within(&by_ref(&value(&name, wrapped))),
                    }
                }
                (_, true) if wrapped => format!(
                    "!{}.is_some_and(|n| !(0..={top}).contains(n))",
                    option_ref(&name, true)
                ),
                (_, true) => format!("!{name}.is_some_and(|n| !(0..={top}).contains(&n))"),
                (_, false) => format!("(0..={top}).contains({})", by_ref(&value(&name, wrapped))),
            }
        }
        Expr::TimeCmp { left, op, now } => {
            let now = given(now);
            let (time, nullable, wrapped) = match left {
                TimeOperand::Field { row: r, field } => {
                    (place(r, field), field.nullable, field.wrapped)
                }
                TimeOperand::Input {
                    input: i, nullable, ..
                } => {
                    let (name, wrapped) = input(*i);
                    (name, *nullable, wrapped)
                }
                TimeOperand::Local { name, nullable, .. } => (ident(name), *nullable, false),
            };
            let time_ref = option_ref(&time, wrapped);
            // `t` is a reference: a closure's, or what `expose()` returns.
            let holds = |t: &str, by_ref: bool| {
                let deref = if by_ref { "*" } else { "" };
                format!("{deref}{t} {} {now}", op.symbol())
            };
            match (nullable, op) {
                (false, _) if wrapped => holds(&format!("{time}.expose()"), true),
                (false, _) => holds(&time, false),
                // Null is `!=` every time.
                (true, CmpOp::Ne) => {
                    format!("{time_ref}.is_none_or(|t| {})", holds("t", true))
                }
                (true, _) => format!("{time_ref}.is_some_and(|t| {})", holds("t", true)),
            }
        }
        // The scalars compare by value, whatever text they hold.
        Expr::Compare { left, op, right } => {
            let at = |o: &Operand| match o {
                Operand::Field { row: r, field } => (place(r, field), field.wrapped),
                Operand::Input { input: i, .. } | Operand::Choice { input: i, .. } => input(*i),
                Operand::Number { n, ty } => (number_rust(*n, *ty), false),
                Operand::Local { name, .. } => (ident(name), false),
                Operand::Sum {
                    base,
                    amount,
                    minus,
                } => {
                    let lang = super::Lang::Rust;
                    (
                        super::ir::sum_text(&held(base), &held(amount), *minus, lang),
                        false,
                    )
                }
            };
            let ((l, l_wrapped), (r, r_wrapped)) = (at(left), at(right));
            let opt = |x: &str, wrapped: bool| option_ref(x, wrapped);
            let test = if *op == CmpOp::Ne {
                "is_none_or"
            } else {
                "is_some_and"
            };
            let op = op.symbol();
            match (left.nullable(), right.nullable()) {
                (false, false) => {
                    format!("{} {op} {}", value(&l, l_wrapped), value(&r, r_wrapped))
                }
                (true, false) => {
                    let other = value(&r, r_wrapped);
                    let left = closure_param("left", &other);
                    format!(
                        "{}.{test}(|{left}| *{left} {op} {other})",
                        opt(&l, l_wrapped)
                    )
                }
                (false, true) => {
                    let other = value(&l, l_wrapped);
                    let right = closure_param("right", &other);
                    format!(
                        "{}.{test}(|{right}| {other} {op} *{right})",
                        opt(&r, r_wrapped)
                    )
                }
                (true, true) => format!(
                    "{}.zip({}).{test}(|(left, right)| left {op} right)",
                    opt(&l, l_wrapped),
                    opt(&r, r_wrapped)
                ),
            }
        }
        Expr::Takes {
            value: of,
            ty,
            id,
            column,
        } => {
            let (at, wrapped) = one(of);
            // `x` is a reference where the column takes null, and else a place.
            let within = |x: &str, reference: bool| {
                let int = match (id, reference) {
                    (true, _) => format!("{x}.get()"),
                    (false, true) => format!("*{x}"),
                    (false, false) => x.to_string(),
                };
                match &column.limit {
                    Limit::Text {
                        format: Some(format),
                        ..
                    } => {
                        let text = match (id, reference) {
                            (true, _) => format!("{x}.get()"),
                            (false, true) => x.to_string(),
                            (false, false) => format!("&{x}"),
                        };
                        format!("self::{}({text})", text_format::rust(*format).name)
                    }
                    Limit::Text { min, max, .. } => {
                        // The characters, as the DTO and the database count them.
                        let chars = match id {
                            true => format!("{x}.get().chars().count()"),
                            false => format!("{x}.chars().count()"),
                        };
                        match (min, max) {
                            (0, None) => "true".to_string(),
                            (0, Some(max)) => format!("{chars} <= {max}"),
                            (min, Some(max)) => format!("({min}..={max}).contains(&{chars})"),
                            (1, None) => format!(
                                "!{}.is_empty()",
                                chars.trim_end_matches(".chars().count()")
                            ),
                            (min, None) => format!("{chars} >= {min}"),
                        }
                    }
                    Limit::Range(_) if *ty == Scalar::Int => match column.limit.ints() {
                        (min, LARGEST_INT) => format!("{int} >= {min}"),
                        (min, max) if min == -LARGEST_INT => format!("{int} <= {max}"),
                        (min, max) => format!("({min}..={max}).contains({})", self::by_ref(&int)),
                    },
                    Limit::Range(range) => {
                        let ty = ty.name();
                        let bound = |n: &_| format!("{ty}({STRING}::from(\"{n}\"))");
                        let x = match (id, reference) {
                            (true, _) => format!("*{x}.get()"),
                            (false, true) => format!("*{x}"),
                            (false, false) => x.to_string(),
                        };
                        match (&range.min, &range.max) {
                            (Some(min), Some(max)) => format!(
                                "({}..={}).contains({})",
                                bound(min),
                                bound(max),
                                self::by_ref(&x)
                            ),
                            (Some(min), None) => format!("{x} >= {}", bound(min)),
                            (None, Some(max)) => format!("{x} <= {}", bound(max)),
                            (None, None) => "true".to_string(),
                        }
                    }
                }
            };
            if of.nullable() {
                format!(
                    "{}.is_none_or(|x| {})",
                    option_ref(&at, wrapped),
                    within("x", true)
                )
            } else if wrapped {
                within(&format!("{at}.expose()"), true)
            } else {
                within(&at, false)
            }
        }
        Expr::SumTaken { base, add, column } => {
            super::ir::sum_taken(&held(base), add, &held, column, super::Lang::Rust)
        }
        Expr::InputIsNull { input: i } => format!("{}.is_none()", input(*i).0),
        Expr::LocalIsNull { name } => format!("{}.is_none()", ident(name)),
        Expr::InputEnumEq {
            input: i,
            nullable,
            enum_ty,
            value,
        } => {
            let v = format!("{enum_ty}::{}", variant_ident(&value.ident));
            if *nullable {
                let (name, wrapped) = input(*i);
                some_cmp(&name, wrapped, "==", &v)
            } else {
                format!("{} == {v}", given(i))
            }
        }
        Expr::InputBoolEq {
            input: i,
            nullable: true,
            value,
        } => {
            let (name, wrapped) = input(*i);
            some_cmp(&name, wrapped, "==", &value.to_string())
        }
        Expr::InputBoolEq {
            input: i, value, ..
        } => {
            if *value {
                given(i)
            } else {
                format!("!{}", given(i))
            }
        }
        Expr::KeyEq {
            child,
            child_field,
            parent,
            parent_field,
        } => {
            let c = place(child, child_field);
            let p = read(parent, parent_field);
            if child_field.nullable {
                format!(
                    "{} == {OPTION}::Some({})",
                    option_ref(&c, child_field.wrapped),
                    by_ref(&p)
                )
            } else {
                format!("{} == {p}", read(child, child_field))
            }
        }
        Expr::Exists {
            input: i,
            elem,
            body,
        } => format!("{}.iter().any(|{}| {})", input(*i).0, row(*elem), go(body)),
        Expr::Forall {
            input: i,
            elem,
            body,
        } => format!("{}.iter().all(|{}| {})", input(*i).0, row(*elem), go(body)),
        Expr::Count {
            input: i,
            elem,
            body,
            op,
            n,
        } => format!(
            "{}.iter().filter(|{}| {}).count() {} {n}",
            input(*i).0,
            row(*elem),
            go(body),
            op.symbol()
        ),
        Expr::Total(t) => {
            let decimal = t.is_decimal();
            // A decimal's text, by its place.
            let digits = |at: &str, wrapped: bool, ty: Option<Scalar>| match (ty, wrapped) {
                (Some(Scalar::Money | Scalar::Decimal), true) => format!("{at}.expose().0"),
                (Some(Scalar::Money | Scalar::Decimal), false) => format!("{at}.0"),
                _ => format!(
                    "::std::string::ToString::to_string({})",
                    by_ref(&value(at, wrapped))
                ),
            };
            let tally = |t: &super::ir::Tally| {
                let mut rows = format!("{}.iter()", input(t.input).0);
                if t.of != Expr::True {
                    rows.push_str(&format!(".filter(|{}| {})", row(t.elem), go(&t.of)));
                }
                let (bound, worth) = match (&t.amount, decimal) {
                    (None, false) => return format!("({rows}.count() as i128)"),
                    (None, true) => ("_".to_string(), format!("{STRING}::from(\"1\")")),
                    (Some(f), false) => (row(t.elem), format!("i128::from({})", read(&t.elem, f))),
                    (Some(f), true) => {
                        let ty = match f.ty {
                            FieldType::Scalar(ty) => Some(ty),
                            _ => None,
                        };
                        let text = digits(&place(&t.elem, f), f.wrapped, ty);
                        let owned = match ty {
                            Some(Scalar::Int) => text,
                            _ => format!("{text}.clone()"),
                        };
                        (row(t.elem), owned)
                    }
                };
                match decimal {
                    true => format!("rdra_sum_decimals({rows}.map(|{bound}| {worth}))"),
                    false => format!("{rows}.map(|{bound}| {worth}).sum::<i128>()"),
                }
            };
            let right = match (&t.right, decimal) {
                (super::ir::Against::Rows(other), _) => tally(other),
                (super::ir::Against::Value(Operand::Number { n, .. }), false) => n.to_string(),
                (super::ir::Against::Value(Operand::Number { n, .. }), true) => {
                    format!("\"{n}\"")
                }
                (super::ir::Against::Value(v), false) => {
                    let (at, wrapped) = one(v);
                    format!("i128::from({})", value(&at, wrapped))
                }
                (super::ir::Against::Value(v), true) => {
                    let (at, wrapped) = one(v);
                    digits(&at, wrapped, v.scalar())
                }
            };
            let left = tally(&t.left);
            if !decimal {
                return format!("{left} {} {right}", t.op.symbol());
            }
            let test = match t.op {
                CmpOp::Eq => "is_eq",
                CmpOp::Ne => "is_ne",
                CmpOp::Lt => "is_lt",
                CmpOp::Le => "is_le",
                CmpOp::Gt => "is_gt",
                CmpOp::Ge => "is_ge",
            };
            let right = match right.starts_with('"') {
                true => right,
                false => format!("&{right}"),
            };
            format!("rdra_compare_decimals(&{left}, {right}).{test}()")
        }
    }
}

// ── Rule checks ──────────────────────────────────────────────────────────────

pub(super) fn print_validators(domain: &DomainModel, out: &mut String) {
    if domain.validators.is_empty() {
        return;
    }
    out.push_str("// ── Rule checks ──\n\n");
    let row = |_: usize| "self".to_string();
    for v in &domain.validators {
        out.push_str(&format!("impl {} {{\n", v.ty));
        out.push_str(
            "    /// The rules this row breaks, by the names `check` reports: empty when it keeps them all.\n",
        );
        out.push_str("    pub fn rule_violations(&self) -> ::std::vec::Vec<&'static str> {\n");
        if v.rules.is_empty() {
            out.push_str("        ::std::vec::Vec::new()\n    }\n}\n\n");
            continue;
        }
        out.push_str("        let mut out = ::std::vec::Vec::new();\n");
        for rule in &v.rules {
            out.push_str(&format!(
                "        // {}\n        if {} {{\n            out.push({});\n        }}\n",
                one_line(&rule.text),
                expr(&rule.expr.fails(), &row, &|_| (String::new(), false)),
                string_literal(&rule.name)
            ));
        }
        out.push_str("        out\n    }\n}\n\n");
    }
    for sum in &domain.sums {
        out.push_str(&format!("impl {} {{\n", sum.name));
        out.push_str(
            "    /// The rules this row breaks, by its state: empty when it keeps them all.\n",
        );
        out.push_str("    pub fn rule_violations(&self) -> ::std::vec::Vec<&'static str> {\n        match self {\n");
        for variant in &sum.variants {
            out.push_str(&format!(
                "            Self::{}(state) => state.rule_violations(),\n",
                variant_ident(&variant.value.ident)
            ));
        }
        out.push_str("        }\n    }\n}\n\n");
    }
}

// ── Rows and dispatch ────────────────────────────────────────────────────────

pub(super) fn print_rows(domain: &DomainModel, serde: bool, out: &mut String) {
    if domain.sums.is_empty() {
        return;
    }
    out.push_str("// ── Rows: the flat shape a store or the wire holds ──\n\n");
    out.push_str(&format!(
        r#"/// A row that fits no state of its entity: `from_row` refuses it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidRow {{
    /// The entity.
    pub entity: &'static str,
    /// The column that breaks what the state requires.
    pub column: &'static str,
    /// What the state requires of it.
    pub reason: &'static str,
}}

impl {FMT}::Display for InvalidRow {{
    fn fmt(&self, f: &mut {FMT}::Formatter<'_>) -> {FMT}::Result {{
        write!(f, "{{}}.{{}}: {{}}", self.entity, self.column, self.reason)
    }}
}}

impl ::std::error::Error for InvalidRow {{}}

"#
    ));
    for sum in &domain.sums {
        let FieldType::Enum(tag_enum) = &sum.tag.ty else {
            continue;
        };
        out.push_str(&format!(
            "/// Every column of {} as the data layer declares it: the shape a store or the wire holds. The\n/// scalars it holds were parsed when it was built.\n",
            sum.entity
        ));
        out.push_str(&flat_derive(&sum.row_fields, serde));
        let wires: Vec<Field> = sum
            .row_fields
            .iter()
            .map(|f| Field {
                name: f.wire.clone(),
                ..f.clone()
            })
            .collect();
        out.push_str(&allow_names(&wires));
        out.push_str(&format!("pub struct {} {{\n", sum.row));
        for f in &sum.row_fields {
            out.push_str(&format!("    /// The column `{}`.\n", f.wire));
            out.push_str(&serde_rename(&f.wire, serde));
            out.push_str(&format!("    pub {}: {},\n", ident(&f.wire), typed(f)));
        }
        out.push_str("}\n\n");
        out.push_str(&redacted_debug(&sum.row, &sum.row_fields));

        // TryFrom<Row>. A tag column marked `@null` holds null in no state: such a row is an
        // `InvalidRow`, and the row of a state holds its tag.
        let tag_nullable = sum
            .row_fields
            .iter()
            .any(|f| f.wire == sum.tag.wire && f.nullable);
        let tag_value = |vi: &str| {
            if tag_nullable {
                format!("{OPTION}::Some({tag_enum}::{vi})")
            } else {
                format!("{tag_enum}::{vi}")
            }
        };
        let invalid = |column: &str, reason: String| {
            format!(
                "InvalidRow {{ entity: {}, column: {}, reason: {} }}",
                string_literal(&sum.entity),
                string_literal(column),
                string_literal(&reason)
            )
        };
        out.push_str(&format!(
            "impl ::core::convert::TryFrom<{row}> for {sum} {{\n    type Error = InvalidRow;\n\n    /// The state of a row, or why the row fits none.\n    fn try_from(row: {row}) -> {RESULT}<Self, InvalidRow> {{\n        match row.{tag} {{\n",
            row = sum.row,
            sum = sum.name,
            tag = ident(&sum.tag.wire)
        ));
        for v in &sum.variants {
            let vi = variant_ident(&v.value.ident);
            out.push_str(&format!("            {} => {{\n", tag_value(&vi)));
            for f in &v.always_null {
                out.push_str(&format!(
                    "                if row.{}.is_some() {{\n                    return {RESULT}::Err({});\n                }}\n",
                    ident(&f.wire),
                    invalid(&f.wire, format!("null in the state {}", v.value.wire))
                ));
            }
            let mut inits = Vec::new();
            for f in &v.fields {
                let declared = sum.row_fields.iter().find(|r| r.wire == f.wire);
                if declared.is_some_and(|d| d.nullable) && !f.nullable {
                    let local = format!("present_{}", f.wire);
                    out.push_str(&format!(
                        "                let {OPTION}::Some({local}) = row.{} else {{\n                    return {RESULT}::Err({});\n                }};\n",
                        ident(&f.wire),
                        invalid(&f.wire, format!("present in the state {}", v.value.wire))
                    ));
                    let v = rewrap(local, false, false, f.wrapped);
                    inits.push(format!("{}: {v}", ident(&f.name)));
                } else {
                    let v = rewrap(
                        format!("row.{}", ident(&f.wire)),
                        f.nullable,
                        false,
                        f.wrapped,
                    );
                    inits.push(format!("{}: {v}", ident(&f.name)));
                }
            }
            let state = if inits.is_empty() {
                format!("{} {{}}", v.name)
            } else {
                format!("{} {{ {} }}", v.name, inits.join(", "))
            };
            out.push_str(&format!(
                "                {RESULT}::Ok(Self::{vi}({state}))\n            }}\n"
            ));
        }
        if tag_nullable {
            out.push_str(&format!(
                "            {OPTION}::None => {RESULT}::Err({}),\n",
                invalid(&sum.tag.wire, "null, which is no state".to_string())
            ));
        }
        out.push_str("        }\n    }\n}\n\n");

        // From<Sum> for Row.
        out.push_str(&format!(
            "impl ::core::convert::From<{sum}> for {row} {{\n    /// The flat row of a state.\n    fn from(state: {sum}) -> Self {{\n        match state {{\n",
            row = sum.row,
            sum = sum.name
        ));
        for v in &sum.variants {
            let vi = variant_ident(&v.value.ident);
            let mut inits = Vec::new();
            for f in &sum.row_fields {
                let name = ident(&f.wire);
                if f.wire == sum.tag.wire {
                    inits.push(format!("{name}: {}", tag_value(&vi)));
                } else if v.always_null.iter().any(|n| n.wire == f.wire) {
                    inits.push(format!("{name}: {OPTION}::None"));
                } else if let Some(vf) = v.fields.iter().find(|x| x.wire == f.wire) {
                    let value = format!("s.{}", ident(&vf.name));
                    let value = rewrap(value, vf.nullable, vf.wrapped, false);
                    if f.nullable && !vf.nullable {
                        inits.push(format!("{name}: {OPTION}::Some({value})"));
                    } else {
                        inits.push(format!("{name}: {value}"));
                    }
                }
            }
            let bind = if inits.iter().any(|i| i.contains("s.")) {
                "s"
            } else {
                "_"
            };
            out.push_str(&format!(
                "            {}::{vi}({bind}) => Self {{ {} }},\n",
                sum.name,
                inits.join(", ")
            ));
        }
        out.push_str("        }\n    }\n}\n\n");

        out.push_str(&format!(
            "impl {sum} {{\n    /// The state of a row, or why the row fits none: [`TryFrom`] by name.\n    ///\n    /// # Errors\n    ///\n    /// [`InvalidRow`] when the row fits no state.\n    pub fn from_row(row: {row}) -> {RESULT}<Self, InvalidRow> {{\n        <Self as ::core::convert::TryFrom<{row}>>::try_from(row)\n    }}\n\n    /// The flat row of this state: [`From`] by name.\n    pub fn into_row(self) -> {row} {{\n        {row}::from(self)\n    }}\n}}\n\n",
            row = sum.row,
            sum = sum.name
        ));
    }
}

pub(super) fn print_dispatchers(domain: &DomainModel, out: &mut String) {
    use super::snake;
    if domain.dispatchers.is_empty() {
        return;
    }
    out.push_str("// ── Dispatch: run a use case from whatever states its rows are in ──\n\n");
    for d in &domain.dispatchers {
        let error = domain.error_name(&d.usecase);
        out.push_str(&format!(
            "/// What `{}` returns when the use case runs.\n",
            snake(&d.name)
        ));
        out.push_str("#[derive(Debug, Clone, PartialEq, Eq)]\n");
        out.push_str(&format!("pub enum {} {{\n", d.outcome));
        for c in &d.cases {
            out.push_str(&format!(
                "    /// `{}` ran.\n    {}({}),\n",
                fn_ident(&c.function),
                c.case,
                c.result
            ));
        }
        out.push_str("}\n\n");
        out.push_str(&format!(
            "/// Runs {} from whatever states its rows are in: the transition function of those states.\n///\n/// # Errors\n///\n/// `NotEnabled` when the rows are in states it does not run from, and what the transition\n/// function returns.\n",
            d.usecase
        ));
        let mut params: Vec<String> = d
            .rows
            .iter()
            .map(|(n, ty)| format!("{}: {ty}", ident(n)))
            .collect();
        for (n, ty) in &d.marks {
            params.push(format!("{}: {ty}", ident(n)));
        }
        for i in &d.inputs {
            let ty = input_type(i);
            let ty = if i.nullable {
                format!("{OPTION}<{ty}>")
            } else {
                ty
            };
            params.push(format!("{}: {ty}", ident(&i.name)));
        }
        for (n, ty) in &d.choices {
            params.push(format!("{}: {ty}", ident(n)));
        }
        out.push_str(&allow_arguments(params.len(), ""));
        out.push_str(&format!(
            "pub fn {}({}) -> {RESULT}<{}, {error}> {{\n",
            snake(&d.name),
            params.join(", "),
            d.outcome
        ));
        let scrutinee: Vec<String> = d.rows.iter().map(|(n, _)| ident(n)).collect();
        out.push_str(&format!("    match ({},) {{\n", scrutinee.join(", ")));
        for c in &d.cases {
            let pats: Vec<String> = c
                .states
                .iter()
                .zip(&d.rows)
                .map(|(s, (n, ty))| match s {
                    Some((_, _, value)) => {
                        format!("{ty}::{}({})", variant_ident(&value.ident), ident(n))
                    }
                    None => ident(n),
                })
                .collect();
            let mut args: Vec<String> = d.rows.iter().map(|(n, _)| ident(n)).collect();
            args.extend(d.marks.iter().map(|(n, _)| ident(n)));
            args.extend(c.inputs.iter().map(|i| ident(&d.inputs[*i].name)));
            let call = format!("{}({})", fn_ident(&c.function), args.join(", "));
            let body = format!("{call}.map({}::{})", d.outcome, c.case);
            let guard: Vec<String> = c
                .choice
                .iter()
                .map(|(i, v)| {
                    let (n, ty) = &d.choices[*i];
                    format!("{} == {ty}::{}", ident(n), variant_ident(&v.ident))
                })
                .collect();
            let guard = if guard.is_empty() {
                String::new()
            } else {
                format!(" if {}", guard.join(" && "))
            };
            out.push_str(&format!(
                "        ({},){guard} => {body},\n",
                pats.join(", ")
            ));
        }
        // A catch-all arm only where the cases leave some combination of states out.
        let combos: usize = d
            .rows
            .iter()
            .enumerate()
            .map(|(r, (_, ty))| {
                if d.cases.iter().any(|c| c.states[r].is_some()) {
                    domain
                        .sums
                        .iter()
                        .find(|s| s.name == *ty)
                        .map_or(1, |s| s.variants.len())
                } else {
                    1
                }
            })
            .product();
        // A guarded arm never counts as covering its states.
        let guarded = d.cases.iter().any(|c| !c.choice.is_empty());
        if guarded || d.cases.len() < combos {
            let usecase = string_literal(&d.usecase);
            if d.unmet.is_empty() {
                out.push_str(&format!(
                    "        _ => {RESULT}::Err({error}::NotEnabled(NotEnabled::new({usecase}))),\n"
                ));
            } else {
                let read = |r: usize| d.unmet.iter().any(|c| c.states.iter().any(|s| s.0 == r));
                let pats: Vec<String> = (d.rows.iter().enumerate())
                    .map(|(r, (n, _))| if read(r) { ident(n) } else { "_".to_string() })
                    .collect();
                out.push_str(&format!(
                    "        ({},) => {{\n            let mut refused = NotEnabled::new({usecase});\n",
                    pats.join(", ")
                ));
                for c in &d.unmet {
                    let fails: Vec<String> = (c.states.iter())
                        .map(|(r, v)| {
                            let (n, ty) = &d.rows[*r];
                            format!(
                                "matches!({}, {ty}::{}(_))",
                                ident(n),
                                variant_ident(&v.ident)
                            )
                        })
                        .collect();
                    out.push_str(&format!(
                        "            if {} {{\n                refused.conditions.push({});\n            }}\n",
                        fails.join(" || "),
                        rejected(&c.id, &c.label, c.site.as_deref())
                    ));
                }
                out.push_str(&format!(
                    "            {RESULT}::Err({error}::NotEnabled(refused))\n        }}\n"
                ));
            }
        }
        out.push_str("    }\n}\n\n");
    }
}
