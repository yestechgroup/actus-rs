//! Day count fractions (ACTUS techspec section "Year Fraction Convention").

use chrono::{Datelike, NaiveDate, NaiveDateTime, NaiveTime, Timelike};
use rust_decimal::Decimal;

use actus_model::DayCountConvention;

use crate::num::ck;
use crate::EngineError;

/// ACTUS timestamp normalisation (techspec section "Date/Time").
///
/// ACTUS interprets the timestamp `23:59:59` as midnight (i.e. as the
/// beginning of the following day, `00:00:00`), because many ISO 8601
/// implementations lack the `24:00:00` format. All engine date arithmetic
/// normalises timestamps through this function first.
pub fn normalize_timestamp(t: NaiveDateTime) -> NaiveDateTime {
    if t.hour() == 23 && t.minute() == 59 && t.second() == 59 {
        t.date()
            .succ_opt()
            .and_then(|d| d.and_hms_opt(0, 0, 0))
            .unwrap_or(t)
    } else {
        t
    }
}

fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

/// The number of days in `month` (1-12) of the proleptic Gregorian `year`.
pub(crate) fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        4 | 6 | 9 | 11 => 30,
        2 if is_leap_year(year) => 29,
        2 => 28,
        _ => 31,
    }
}

fn is_last_day_of_month(t: NaiveDateTime) -> bool {
    t.date().day() == days_in_month(t.year(), t.month())
}

/// ACTUS day count fraction (DCF) (techspec section "Year Fraction Convention").
///
/// Returns the fraction of a year between `start` and `end` under the day
/// count convention `dcc`. Implemented conventions (dictionary v1.4
/// vocabulary):
///
/// - `A365`: actual days / 365 (fixed).
/// - `A360`: actual days / 360 (fixed).
/// - `Aa`: actual/actual, summing actual days of each calendar year divided
///   by 365 (non-leap years) or 366 (leap years).
/// - `ThirtyE360` (Eurobond): `((y2-y1)*360 + (m2-m1)*30 + (d2-d1)) / 360`
///   with both day-of-month values capped at 30.
/// - `ThirtyE360Isda`: as `ThirtyE360`, but a day of month that is the last
///   day of its month (February included) counts as 30 on both ends
///   (SI-019).
/// - `TwentyEightE336`: `((y2-y1)*336 + (m2-m1)*28 +
///   (min(d2,28)-min(d1,28))) / 336`.
///
/// The 30U/360 (US) and BUS/252 conventions are outside the v1.4 dictionary
/// vocabulary and are exposed as [`day_count_fraction_30u360`] and
/// [`day_count_fraction_bus252`].
///
/// Fractions are computed in exact `Decimal` arithmetic; no floating point is
/// involved. Both inputs are normalised via [`normalize_timestamp`]. The
/// function is undefined for `end < start` and returns
/// [`EngineError::InvalidDayCountRange`].
pub fn day_count_fraction(
    start: NaiveDateTime,
    end: NaiveDateTime,
    dcc: DayCountConvention,
) -> Result<Decimal, EngineError> {
    let start = normalize_timestamp(start);
    let end = normalize_timestamp(end);
    if end < start {
        return Err(EngineError::InvalidDayCountRange {
            start: start.to_string(),
            end: end.to_string(),
        });
    }
    let fraction = match dcc {
        DayCountConvention::A365 => actual_over_fixed(start, end, 365)?,
        DayCountConvention::A360 => actual_over_fixed(start, end, 360)?,
        DayCountConvention::Aa => actual_actual(start, end)?,
        DayCountConvention::ThirtyE360 => thirty_e_360(start, end, false)?,
        DayCountConvention::ThirtyE360Isda => thirty_e_360(start, end, true)?,
        DayCountConvention::TwentyEightE336 => twenty_eight_e_336(start, end)?,
    };
    Ok(fraction)
}

/// 30U/360 (US, NASD) day count fraction.
///
/// Not part of the v1.4 dictionary vocabulary, provided for completeness:
/// `d1 = 31 -> 30`, `d2 = 31 and d1 in (30, 31) -> 30`, then
/// `((y2-y1)*360 + (m2-m1)*30 + (d2-d1)) / 360`.
pub fn day_count_fraction_30u360(
    start: NaiveDateTime,
    end: NaiveDateTime,
) -> Result<Decimal, EngineError> {
    let start = normalize_timestamp(start);
    let end = normalize_timestamp(end);
    if end < start {
        return Err(EngineError::InvalidDayCountRange {
            start: start.to_string(),
            end: end.to_string(),
        });
    }
    thirty_u_360(start, end)
}

/// BUS/252 (business days / 252) day count fraction.
///
/// Not part of the v1.4 dictionary vocabulary, provided for completeness:
/// counts Monday-to-Friday days in `[start, end)` and divides by 252.
pub fn day_count_fraction_bus252(
    start: NaiveDateTime,
    end: NaiveDateTime,
) -> Result<Decimal, EngineError> {
    let start = normalize_timestamp(start);
    let end = normalize_timestamp(end);
    if end < start {
        return Err(EngineError::InvalidDayCountRange {
            start: start.to_string(),
            end: end.to_string(),
        });
    }
    business_days_over_fixed(start, end, 252)
}

fn actual_over_fixed(
    start: NaiveDateTime,
    end: NaiveDateTime,
    basis: i64,
) -> Result<Decimal, EngineError> {
    let days = whole_days(start, end);
    (ck(Decimal::from(days)) / Decimal::from(basis)).get()
}

fn whole_days(start: NaiveDateTime, end: NaiveDateTime) -> i64 {
    end.signed_duration_since(start).num_days()
}

fn actual_actual(start: NaiveDateTime, end: NaiveDateTime) -> Result<Decimal, EngineError> {
    let mut cursor = start;
    let mut total = ck(Decimal::ZERO);
    while cursor < end {
        // At the last representable year there is no next January 1; the
        // segment then simply runs to `end`. (`checked_add` covers the
        // `i32` year itself; chrono's range ends far below `i32::MAX`.)
        let year_end = cursor
            .year()
            .checked_add(1)
            .and_then(|next| NaiveDate::from_ymd_opt(next, 1, 1))
            .map_or(end, |date| date.and_time(NaiveTime::MIN));
        let segment_end = if year_end < end { year_end } else { end };
        let days = whole_days(cursor, segment_end);
        let basis = if is_leap_year(cursor.year()) {
            366
        } else {
            365
        };
        total = total + ck(Decimal::from(days)) / Decimal::from(basis);
        cursor = segment_end;
    }
    total.get()
}

fn thirty_e_360(
    start: NaiveDateTime,
    end: NaiveDateTime,
    isda: bool,
) -> Result<Decimal, EngineError> {
    let (d1, d2) = if isda {
        // ISDA: a date that is the last day of its month counts as day 30,
        // February included, on both ends (SI-019; the maturity exception
        // for a February `D2` needs a termination date the interface lacks).
        let day = |t: NaiveDateTime| {
            if is_last_day_of_month(t) {
                30
            } else {
                t.day()
            }
        };
        (day(start), day(end))
    } else {
        (start.day().min(30), end.day().min(30))
    };
    thirty_basis_fraction(start, end, d1, d2, 30, 360)
}

fn thirty_u_360(start: NaiveDateTime, end: NaiveDateTime) -> Result<Decimal, EngineError> {
    let mut d1 = start.day();
    let mut d2 = end.day();
    if d1 == 31 {
        d1 = 30;
    }
    if d2 == 31 && d1 == 30 {
        d2 = 30;
    }
    thirty_basis_fraction(start, end, d1, d2, 30, 360)
}

fn thirty_basis_fraction(
    start: NaiveDateTime,
    end: NaiveDateTime,
    d1: u32,
    d2: u32,
    days_per_month: i64,
    basis: i64,
) -> Result<Decimal, EngineError> {
    // INVARIANT: chrono years lie within ±262_143, months in 1..=12 and days
    // in 1..=31, so the month span stays below 7e6 and the day count below
    // 3e8: none of these `i64` operations can overflow.
    #[allow(clippy::arithmetic_side_effects)]
    let days = {
        let month_span = (i64::from(end.year()) - i64::from(start.year())) * 12
            + i64::from(end.month())
            - i64::from(start.month());
        month_span * days_per_month + i64::from(d2) - i64::from(d1)
    };
    (ck(Decimal::from(days)) / Decimal::from(basis)).get()
}

fn twenty_eight_e_336(start: NaiveDateTime, end: NaiveDateTime) -> Result<Decimal, EngineError> {
    let d1 = start.day().min(28);
    let d2 = end.day().min(28);
    thirty_basis_fraction(start, end, d1, d2, 28, 336)
}

fn business_days_over_fixed(
    start: NaiveDateTime,
    end: NaiveDateTime,
    basis: i64,
) -> Result<Decimal, EngineError> {
    let mut count: i64 = 0;
    let mut cursor = start.date();
    let last = end.date();
    while cursor < last {
        let weekday = cursor.weekday();
        if !matches!(weekday, chrono::Weekday::Sat | chrono::Weekday::Sun) {
            // At most one per calendar day in chrono's range: no saturation.
            count = count.saturating_add(1);
        }
        cursor = match cursor.succ_opt() {
            Some(next) => next,
            None => break,
        };
    }
    (ck(Decimal::from(count)) / Decimal::from(basis)).get()
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal::Decimal;
    use rust_decimal_macros::dec;

    fn t(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S").unwrap()
    }

    fn assert_close(actual: Decimal, expected: Decimal) {
        let tolerance = dec!(0.0000000001);
        assert!(
            (actual - expected).abs() < tolerance,
            "actual {actual} vs expected {expected}"
        );
    }

    #[test]
    fn same_day_is_zero_for_every_convention() {
        let cases = [
            DayCountConvention::A365,
            DayCountConvention::A360,
            DayCountConvention::Aa,
            DayCountConvention::ThirtyE360,
            DayCountConvention::ThirtyE360Isda,
            DayCountConvention::TwentyEightE336,
        ];
        for dcc in cases {
            let fraction =
                day_count_fraction(t("2013-01-01T00:00:00"), t("2013-01-01T00:00:00"), dcc)
                    .unwrap();
            assert_eq!(fraction, Decimal::ZERO, "convention {dcc:?}");
        }
        let extra = [
            day_count_fraction_30u360(t("2013-01-01T00:00:00"), t("2013-01-01T00:00:00")).unwrap(),
            day_count_fraction_bus252(t("2013-01-01T00:00:00"), t("2013-01-01T00:00:00")).unwrap(),
        ];
        for fraction in extra {
            assert_eq!(fraction, Decimal::ZERO);
        }
    }

    #[test]
    fn thirty_e_360_isda_counts_a_31st_start_as_day_30() {
        // ISDA 2006 4.16(h): a D1 that is the last day of its month is 30,
        // whichever month (SI-019). Jan 31 to Feb 28 2033 is 30 days:
        // (2 - 1) x 30 + 30 - 30.
        let fraction = day_count_fraction(
            t("2033-01-31T00:00:00"),
            t("2033-02-28T00:00:00"),
            DayCountConvention::ThirtyE360Isda,
        )
        .unwrap();
        assert_eq!(fraction, dec!(30) / dec!(360));
        // A 31st start into a 31st end: 30 days, as 30E/360.
        let fraction = day_count_fraction(
            t("2033-03-31T00:00:00"),
            t("2033-05-31T00:00:00"),
            DayCountConvention::ThirtyE360Isda,
        )
        .unwrap();
        assert_eq!(fraction, dec!(60) / dec!(360));
    }

    #[test]
    fn pam01_jan_to_feb_is_31_over_365() {
        let fraction = day_count_fraction(
            t("2013-01-01T00:00:00"),
            t("2013-02-01T00:00:00"),
            DayCountConvention::A365,
        )
        .unwrap();
        assert_eq!(fraction, Decimal::new(31, 0) / Decimal::new(365, 0));
        assert_close(fraction, dec!(0.0849315068493151));
        assert_close(fraction * dec!(3000) * dec!(0.1), dec!(25.4794520547945));
    }

    #[test]
    fn a360_jan_to_feb_is_31_over_360() {
        let fraction = day_count_fraction(
            t("2013-01-01T00:00:00"),
            t("2013-02-01T00:00:00"),
            DayCountConvention::A360,
        )
        .unwrap();
        assert_eq!(fraction, Decimal::new(31, 0) / Decimal::new(360, 0));
    }

    #[test]
    fn a365_spans_leap_year_with_actual_days() {
        let fraction = day_count_fraction(
            t("2020-01-01T00:00:00"),
            t("2020-03-01T00:00:00"),
            DayCountConvention::A365,
        )
        .unwrap();
        assert_eq!(fraction, Decimal::new(60, 0) / Decimal::new(365, 0));
    }

    #[test]
    fn aa_same_non_leap_year_is_days_over_365() {
        let fraction = day_count_fraction(
            t("2013-01-01T00:00:00"),
            t("2013-01-31T00:00:00"),
            DayCountConvention::Aa,
        )
        .unwrap();
        assert_eq!(fraction, Decimal::new(30, 0) / Decimal::new(365, 0));
        assert_close(fraction * dec!(5000) * dec!(0.08), dec!(32.8767123287671));
    }

    #[test]
    fn aa_splits_years_across_leap_boundary() {
        let fraction = day_count_fraction(
            t("2015-12-01T00:00:00"),
            t("2016-01-15T00:00:00"),
            DayCountConvention::Aa,
        )
        .unwrap();
        let expected =
            Decimal::new(31, 0) / Decimal::new(365, 0) + Decimal::new(14, 0) / Decimal::new(366, 0);
        assert_close(fraction, expected);
    }

    #[test]
    fn aa_whole_leap_year_is_one() {
        let fraction = day_count_fraction(
            t("2020-01-01T00:00:00"),
            t("2021-01-01T00:00:00"),
            DayCountConvention::Aa,
        )
        .unwrap();
        assert_close(fraction, Decimal::ONE);
    }

    #[test]
    fn thirty_e_360_caps_both_day_counts() {
        let fraction = day_count_fraction(
            t("2013-02-28T00:00:00"),
            t("2013-03-31T00:00:00"),
            DayCountConvention::ThirtyE360,
        )
        .unwrap();
        assert_eq!(fraction, Decimal::new(32, 0) / Decimal::new(360, 0));
        assert_close(fraction * dec!(3000) * dec!(0.1), dec!(26.6666666666667));
    }

    #[test]
    fn thirty_e_360_caps_start_day_at_30() {
        let fraction = day_count_fraction(
            t("2013-01-31T00:00:00"),
            t("2013-02-28T00:00:00"),
            DayCountConvention::ThirtyE360,
        )
        .unwrap();
        assert_eq!(fraction, Decimal::new(28, 0) / Decimal::new(360, 0));
        assert_close(fraction * dec!(3000) * dec!(0.1), dec!(23.3333333333333));
    }

    #[test]
    fn thirty_e_360_full_year_is_one() {
        let fraction = day_count_fraction(
            t("2013-01-01T00:00:00"),
            t("2014-01-01T00:00:00"),
            DayCountConvention::ThirtyE360,
        )
        .unwrap();
        assert_eq!(fraction, Decimal::ONE);
    }

    #[test]
    fn thirty_u_360_only_caps_end_when_start_was_capped() {
        let jan_to_mar =
            day_count_fraction_30u360(t("2013-01-31T00:00:00"), t("2013-03-31T00:00:00")).unwrap();
        assert_eq!(jan_to_mar, Decimal::new(60, 0) / Decimal::new(360, 0));

        let feb_to_mar =
            day_count_fraction_30u360(t("2013-02-28T00:00:00"), t("2013-03-31T00:00:00")).unwrap();
        assert_eq!(feb_to_mar, Decimal::new(33, 0) / Decimal::new(360, 0));
    }

    #[test]
    fn twenty_eight_e_336_caps_days_and_uses_336_basis() {
        let fraction = day_count_fraction(
            t("2013-01-15T00:00:00"),
            t("2013-02-20T00:00:00"),
            DayCountConvention::TwentyEightE336,
        )
        .unwrap();
        assert_eq!(fraction, Decimal::new(33, 0) / Decimal::new(336, 0));
    }

    #[test]
    fn bus252_counts_weekdays_only() {
        let fraction =
            day_count_fraction_bus252(t("2013-01-07T00:00:00"), t("2013-01-14T00:00:00")).unwrap();
        assert_eq!(fraction, Decimal::new(5, 0) / Decimal::new(252, 0));
    }

    #[test]
    fn negative_direction_is_an_error() {
        let err = day_count_fraction(
            t("2013-02-01T00:00:00"),
            t("2013-01-01T00:00:00"),
            DayCountConvention::A365,
        )
        .unwrap_err();
        assert!(matches!(err, EngineError::InvalidDayCountRange { .. }));
    }

    #[test]
    fn late_night_timestamp_is_normalised_to_midnight() {
        let fraction = day_count_fraction(
            t("2013-01-31T00:00:00"),
            t("2013-01-31T23:59:59"),
            DayCountConvention::A365,
        )
        .unwrap();
        assert_eq!(fraction, Decimal::ONE / Decimal::new(365, 0));
    }

    #[test]
    fn normalize_timestamp_shifts_end_of_day_only() {
        assert_eq!(
            normalize_timestamp(t("2013-12-31T23:59:59")),
            t("2014-01-01T00:00:00")
        );
        assert_eq!(
            normalize_timestamp(t("2013-12-31T23:58:59")),
            t("2013-12-31T23:58:59")
        );
        assert_eq!(
            normalize_timestamp(t("2013-12-31T00:00:00")),
            t("2013-12-31T00:00:00")
        );
    }

    // Mutation-testing gaps (cargo-mutants, #11).

    #[test]
    fn leap_years_follow_the_gregorian_rule() {
        assert!(is_leap_year(2024));
        assert!(is_leap_year(2000));
        assert!(!is_leap_year(1900));
        assert!(!is_leap_year(2023));
        assert!(!is_leap_year(2025));
    }

    #[test]
    fn thirty_e_360_isda_counts_only_the_last_day_of_february_as_30() {
        let yf = |a: &str, b: &str| {
            day_count_fraction(t(a), t(b), DayCountConvention::ThirtyE360Isda).unwrap()
        };
        // 2023-02-28 is February's last day: D1 = 30, so one month is 30 days.
        assert_eq!(
            yf("2023-02-28T00:00:00", "2023-03-28T00:00:00"),
            dec!(28) / dec!(360)
        );
        // ...and as an end date D2 = 30.
        assert_eq!(
            yf("2023-01-15T00:00:00", "2023-02-28T00:00:00"),
            dec!(45) / dec!(360)
        );
        // 2024-02-28 is not the last day of a leap February.
        assert_eq!(
            yf("2024-02-28T00:00:00", "2024-03-28T00:00:00"),
            dec!(30) / dec!(360)
        );
        // Mid-February is no month end; mid-March neither.
        assert_eq!(
            yf("2024-02-10T00:00:00", "2024-03-10T00:00:00"),
            dec!(30) / dec!(360)
        );
        assert_eq!(
            yf("2023-03-10T00:00:00", "2023-04-20T00:00:00"),
            dec!(40) / dec!(360)
        );
    }
}
