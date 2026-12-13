//! Unix timestamps as UTC date and time (R-14), without a date library.

use super::value::Value;

/// `v` read as a unix timestamp, if it plausibly is one: a whole number of seconds in
/// 1e9..4e9 (2001..2096) or of milliseconds in 1e12..4e12. Other numbers are far more often
/// just numbers, so they get nothing.
/// Gives e.g. `2026-12-13 07:41:00 UTC (seconds)`.
pub fn unix_time(v: &Value) -> Option<String> {
    let n = i64::try_from(&v.to_int()?).ok()?;
    let (secs, millis, unit) = match n {
        1_000_000_000..4_000_000_000 => (n, None, "seconds"),
        1_000_000_000_000..4_000_000_000_000 => (n / 1000, Some(n % 1000), "ms"),
        _ => return None,
    };
    let (y, m, d) = civil_from_days(secs.div_euclid(86_400));
    let t = secs.rem_euclid(86_400);
    let (hh, mm, ss) = (t / 3600, t / 60 % 60, t % 60);
    let ms = millis.map(|ms| format!(".{ms:03}")).unwrap_or_default();
    Some(format!(
        "{y:04}-{m:02}-{d:02} {hh:02}:{mm:02}:{ss:02}{ms} UTC ({unit})"
    ))
}

/// (year, month, day) of the proleptic Gregorian calendar for a count of days since
/// 1970-01-01. Howard Hinnant's `civil_from_days`: shift to eras of 400 years (146097 days)
/// starting on March 1st, so the leap day is the last day of the year.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468; // days from 0000-03-01 to 1970-01-01
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097); // day of era, 0..=146096
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365; // year of era, 0..=399
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // day of year from March 1st
    let mp = (5 * doy + 2) / 153; // month from March, 0..=11
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn civil_dates() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(-1), (1969, 12, 31));
        assert_eq!(civil_from_days(59), (1970, 3, 1));
        assert_eq!(
            civil_from_days(11_016),
            (2000, 2, 29),
            "leap day of a 400 year"
        );
        assert_eq!(civil_from_days(11_017), (2000, 3, 1));
        assert_eq!(
            civil_from_days(47_541),
            (2100, 3, 1),
            "2100 is not a leap year"
        );
        assert_eq!(civil_from_days(47_540), (2100, 2, 28));
        assert_eq!(civil_from_days(-719_468), (0, 3, 1));
    }

    #[test]
    fn civil_dates_are_consecutive() {
        let mut prev = civil_from_days(-800_000);
        for days in -799_999..800_000 {
            let (y, m, d) = civil_from_days(days);
            let next_day = (prev.0, prev.1, prev.2 + 1);
            let next_month = (prev.0, prev.1 + 1, 1);
            let next_year = (prev.0 + 1, 1, 1);
            assert!(
                [next_day, next_month, next_year].contains(&(y, m, d)),
                "{prev:?} -> {:?}",
                (y, m, d)
            );
            prev = (y, m, d);
        }
    }

    #[test]
    fn timestamps() {
        let t = |n: i64| unix_time(&Value::from(n));
        assert_eq!(
            t(1_000_000_000).unwrap(),
            "2001-09-09 01:46:40 UTC (seconds)"
        );
        assert_eq!(
            t(1_797_147_660).unwrap(),
            "2026-12-13 07:41:00 UTC (seconds)"
        );
        assert_eq!(
            t(2_147_483_647).unwrap(),
            "2038-01-19 03:14:07 UTC (seconds)"
        );
        assert_eq!(
            t(1_797_147_660_123).unwrap(),
            "2026-12-13 07:41:00.123 UTC (ms)"
        );
        assert_eq!(
            t(1_000_000_000_007).unwrap(),
            "2001-09-09 01:46:40.007 UTC (ms)"
        );
        assert_eq!(t(999_999_999), None);
        assert_eq!(t(4_000_000_000), None);
        assert_eq!(t(100_000_000_000), None, "between the ranges");
        assert_eq!(t(-1_500_000_000), None);
        assert_eq!(unix_time(&Value::from(i64::MAX)), None);
        let half = Value::Exact(dashu::rational::RBig::from_parts(
            3_000_000_001i64.into(),
            2u8.into(),
        ));
        assert_eq!(unix_time(&half), None, "not a whole number");
    }
}
