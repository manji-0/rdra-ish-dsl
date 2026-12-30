//! Arithmetic on the texts of dates, as the generated functions do it.

/// The date, or the date and time, `minutes` later than `text`, in the same offset: a day is 24
/// hours. `None` where it leaves the years 1 to 9999.
pub(in crate::codegen) fn moved(text: &str, minutes: i64) -> Option<String> {
    let num = |from: usize, to: usize| -> i64 {
        text.get(from..to).and_then(|t| t.parse().ok()).unwrap_or(0)
    };
    // Days on the proleptic Gregorian calendar, with a year that starts in March: day 0 is the
    // first.
    let march = (num(5, 7) + 9) % 12;
    let from = num(0, 4) + 400 - i64::from(march >= 10);
    let day =
        365 * from + from / 4 - from / 100 + from / 400 + (153 * march + 2) / 5 + num(8, 10) - 1;
    let at = ((day * 24 + num(11, 13)) * 60 + num(14, 16))
        .checked_add(minutes)
        .filter(|at| *at >= 0)?;
    let days = at / 1440;
    // Eras of 400 years have the same days.
    let in_era = days % 146_097;
    let of_era = (in_era - in_era / 1460 + in_era / 36_524 - in_era / 146_096) / 365;
    let of_year = in_era - (365 * of_era + of_era / 4 - of_era / 100);
    let month = (5 * of_year + 2) / 153;
    let year = of_era + 400 * (days / 146_097 - 1) + i64::from(month >= 10);
    if !(1..=9999).contains(&year) {
        return None;
    }
    let (month, day) = ((month + 2) % 12 + 1, of_year - (153 * month + 2) / 5 + 1);
    let date = format!("{year:04}-{month:02}-{day:02}");
    if text.len() == 10 {
        return Some(date);
    }
    let rest = text.get(16..)?;
    Some(format!("{date}T{:02}:{:02}{rest}", at / 60 % 24, at % 60))
}

#[cfg(test)]
mod tests {
    use super::moved;

    const DAY: i64 = 1440;

    #[test]
    fn a_date_moves_over_months_leap_years_and_eras() {
        for (from, days, to) in [
            ("2026-01-31", 1, "2026-02-01"),
            ("2024-02-28", 1, "2024-02-29"),
            ("2023-02-28", 1, "2023-03-01"),
            ("1900-02-28", 1, "1900-03-01"),
            ("2000-02-28", 1, "2000-02-29"),
            ("2026-03-01", -1, "2026-02-28"),
            ("2025-12-31", 1, "2026-01-01"),
            ("1999-12-31", 146_097, "2399-12-31"),
            ("0001-01-02", -1, "0001-01-01"),
            ("9999-12-30", 1, "9999-12-31"),
        ] {
            assert_eq!(moved(from, days * DAY).as_deref(), Some(to), "{from}");
        }
        assert_eq!(moved("9999-12-31", DAY), None);
        assert_eq!(moved("0001-01-01", -DAY), None);
        assert_eq!(moved("0001-01-01", -500_000 * DAY), None);
    }

    /// Every day of 800 years follows the one before.
    #[test]
    fn a_day_later_is_the_next_day_of_the_calendar() {
        let mut day = "1600-01-01".to_string();
        for n in 1..=292_194 {
            let next = moved(&day, DAY).expect("a day in the range");
            assert!(next > day, "{day} {next}");
            assert_eq!(moved(&next, -DAY).as_ref(), Some(&day));
            if n % 5000 == 0 {
                assert_eq!(moved("1600-01-01", n * DAY).as_ref(), Some(&next));
            }
            day = next;
        }
        assert_eq!(day, "2400-01-01");
    }

    #[test]
    fn a_time_keeps_its_offset_and_its_seconds() {
        assert_eq!(
            moved("2026-03-28T23:30:15.25+09:00", 45).as_deref(),
            Some("2026-03-29T00:15:15.25+09:00")
        );
        assert_eq!(
            moved("2026-01-01T00:00Z", -1).as_deref(),
            Some("2025-12-31T23:59Z")
        );
    }
}
