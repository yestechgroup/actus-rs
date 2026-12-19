//! Day count fractions (ACTUS techspec section "Year Fraction Convention").

use chrono::{Datelike, NaiveDate, NaiveDateTime, NaiveTime, Timelike};
use rust_decimal::Decimal;

use actus_model::DayCountConvention;

use crate::num::ck;
use crate::{ArithmeticFailure, EngineError};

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

/// A year fraction kept as the exact ratio of two whole numbers, so that an
/// accrual `Y(s, t) × r × N` can multiply first and divide last (#79).
///
/// Rounding the fraction to `Decimal`'s 28 significant digits first (`90 /
/// 365 = 0.2465…`) and then scaling it by a notional and a rate scales the
/// rounding error with it: a 500 000 × 8 % quarter came out
/// `…369850` instead of `…369863`. [`YearFraction::accrue`] rounds once, at
/// the final division.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct YearFraction {
    /// The (weighted) day count; never negative.
    numerator: Decimal,
    /// The year basis; never zero.
    denominator: Decimal,
}

impl YearFraction {
    fn new(numerator: i64, denominator: i64) -> Self {
        YearFraction {
            numerator: Decimal::from(numerator),
            denominator: Decimal::from(denominator),
        }
    }

    /// The fraction as a decimal, rounded once.
    pub(crate) fn value(self) -> Result<Decimal, EngineError> {
        (ck(self.numerator) / self.denominator).get()
    }

    /// `Y × rate × amount`, multiplied first and divided last so that the
    /// result is correctly rounded.
    ///
    /// The exact product is the result times the basis (at most 133 590), so
    /// it overflows for results within that factor of the `Decimal` range,
    /// which the rounded fraction still reaches; those fall back to it.
    pub(crate) fn accrue(self, rate: Decimal, amount: Decimal) -> Result<Decimal, EngineError> {
        match (ck(self.numerator) * rate * amount / self.denominator).get() {
            Err(EngineError::Arithmetic(ArithmeticFailure::Overflow)) => {
                (ck(self.value()?) * rate * amount).get()
            }
            exact => exact,
        }
    }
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
    year_fraction(start, end, dcc)?.value()
}

/// [`day_count_fraction`] as an exact [`YearFraction`].
pub(crate) fn year_fraction(
    start: NaiveDateTime,
    end: NaiveDateTime,
    dcc: DayCountConvention,
) -> Result<YearFraction, EngineError> {
    let (start, end) = ordered(start, end)?;
    Ok(match dcc {
        DayCountConvention::A365 => YearFraction::new(whole_days(start, end), 365),
        DayCountConvention::A360 => YearFraction::new(whole_days(start, end), 360),
        DayCountConvention::Aa => actual_actual(start, end),
        DayCountConvention::ThirtyE360 => thirty_e_360(start, end, false),
        DayCountConvention::ThirtyE360Isda => thirty_e_360(start, end, true),
        DayCountConvention::TwentyEightE336 => twenty_eight_e_336(start, end),
    })
}

/// Both timestamps normalised, or [`EngineError::InvalidDayCountRange`]
/// when `end < start`.
fn ordered(
    start: NaiveDateTime,
    end: NaiveDateTime,
) -> Result<(NaiveDateTime, NaiveDateTime), EngineError> {
    let start = normalize_timestamp(start);
    let end = normalize_timestamp(end);
    if end < start {
        return Err(EngineError::InvalidDayCountRange {
            start: start.to_string(),
            end: end.to_string(),
        });
    }
    Ok((start, end))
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
    let (start, end) = ordered(start, end)?;
    thirty_u_360(start, end).value()
}

/// BUS/252 (business days / 252) day count fraction.
///
/// Not part of the v1.4 dictionary vocabulary, provided for completeness:
/// counts Monday-to-Friday days in `[start, end)` and divides by 252.
pub fn day_count_fraction_bus252(
    start: NaiveDateTime,
    end: NaiveDateTime,
) -> Result<Decimal, EngineError> {
    let (start, end) = ordered(start, end)?;
    business_days_over_fixed(start, end, 252).value()
}

fn whole_days(start: NaiveDateTime, end: NaiveDateTime) -> i64 {
    end.signed_duration_since(start).num_days()
}

/// Actual/actual: the days in non-leap years over 365 plus those in leap
/// years over 366, as one ratio over 365 × 366 when the period spans both.
fn actual_actual(start: NaiveDateTime, end: NaiveDateTime) -> YearFraction {
    let mut cursor = start;
    let (mut common, mut leap) = (0_i64, 0_i64);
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
        // INVARIANT: the segments partition chrono's range, under 2e8 days.
        #[allow(clippy::arithmetic_side_effects)]
        if is_leap_year(cursor.year()) {
            leap += days;
        } else {
            common += days;
        }
        cursor = segment_end;
    }
    // INVARIANT: each count is under 2e8, so the cross products stay below
    // 1e11 and none of these `i64` operations can overflow.
    #[allow(clippy::arithmetic_side_effects)]
    match (common, leap) {
        (_, 0) => YearFraction::new(common, 365),
        (0, _) => YearFraction::new(leap, 366),
        _ => YearFraction::new(common * 366 + leap * 365, 365 * 366),
    }
}

fn thirty_e_360(start: NaiveDateTime, end: NaiveDateTime, isda: bool) -> YearFraction {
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

fn thirty_u_360(start: NaiveDateTime, end: NaiveDateTime) -> YearFraction {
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
) -> YearFraction {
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
    YearFraction::new(days, basis)
}

fn twenty_eight_e_336(start: NaiveDateTime, end: NaiveDateTime) -> YearFraction {
    let d1 = start.day().min(28);
    let d2 = end.day().min(28);
    thirty_basis_fraction(start, end, d1, d2, 28, 336)
}

fn business_days_over_fixed(start: NaiveDateTime, end: NaiveDateTime, basis: i64) -> YearFraction {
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
    YearFraction::new(count, basis)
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

    #[test]
    fn accrual_divides_last_and_is_correctly_rounded() {
        // #79: 500 000 x 8 % x 90 / 365 = 9863.0136986301369863013698630…
        let quarter = year_fraction(
            t("2027-01-01T00:00:00"),
            t("2027-04-01T00:00:00"),
            DayCountConvention::A365,
        )
        .unwrap();
        assert_eq!(
            quarter.accrue(dec!(0.08), dec!(500000)).unwrap(),
            dec!(9863.013698630136986301369863)
        );
        // Rounding the fraction first loses the last two digits.
        assert_eq!(
            quarter.value().unwrap() * dec!(0.08) * dec!(500000),
            dec!(9863.013698630136986301369850)
        );
    }

    #[test]
    fn accrual_beyond_the_exact_product_range_rounds_the_fraction_first() {
        // 365 x 1e27 overflows; the rounded fraction does not.
        let year = YearFraction::new(365, 365);
        let huge = dec!(1000000000000000000000000000);
        assert_eq!(year.accrue(Decimal::ONE, huge).unwrap(), huge);
        assert!(matches!(
            YearFraction::new(366, 365).accrue(dec!(100), huge),
            Err(EngineError::Arithmetic(ArithmeticFailure::Overflow))
        ));
    }

    #[test]
    fn actual_actual_across_a_leap_year_is_one_ratio() {
        // 2023-07-01 to 2024-07-01: 184 days over 365 plus 182 over 366.
        let fraction = year_fraction(
            t("2023-07-01T00:00:00"),
            t("2024-07-01T00:00:00"),
            DayCountConvention::Aa,
        )
        .unwrap();
        assert_eq!(
            fraction,
            YearFraction::new(184 * 366 + 182 * 365, 365 * 366)
        );
        assert_eq!(
            fraction.accrue(Decimal::ONE, dec!(133590)).unwrap(),
            dec!(133774)
        );
        // Within a leap year the basis is 366 alone.
        let leap = year_fraction(
            t("2024-01-01T00:00:00"),
            t("2024-03-01T00:00:00"),
            DayCountConvention::Aa,
        )
        .unwrap();
        assert_eq!(leap, YearFraction::new(60, 366));
    }
}
