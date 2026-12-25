//! Concession cycles.
//!
//! One rule drives everything: a cycle takes its reset day and threshold from
//! the period active on its start date, and runs until the day before that
//! reset day next comes round. The next cycle starts the day after. Cycles are
//! therefore always back to back, even when the reset day changes.
//!
//! Example: reset day 3, then a new period with reset day 15 from 15 Mar.
//! 3 Mar to 2 Apr finishes under the old period, 3 Apr to 14 Apr is a short
//! bridge under the new one, and 15 Apr to 14 May is the first full new cycle.

use chrono::{Datelike, Days, Months, NaiveDate};
use rust_decimal::Decimal;

use crate::model::{Period, PeriodDetails};

pub const DEFAULT_RESET_DAY: u32 = 3;
/// Threshold of the period seeded into an empty database.
pub const LEGACY_THRESHOLD: Decimal = Decimal::from_parts(8100, 0, 0, false, 2);
/// Threshold suggested for a new period.
pub const NEW_PERIOD_THRESHOLD: Decimal = Decimal::from_parts(12200, 0, 0, false, 2);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cycle {
    pub start: NaiveDate,
    /// Inclusive.
    pub end: NaiveDate,
    pub threshold: Decimal,
    pub label: Option<String>,
}

impl Cycle {
    pub fn contains(&self, date: NaiveDate) -> bool {
        self.start <= date && date <= self.end
    }

    /// The (year, month) this cycle is named after.
    pub fn month(&self) -> (i32, u32) {
        (self.start.year(), self.start.month())
    }
}

/// Works out cycles from the full list of periods.
#[derive(Debug, Clone)]
pub struct CycleCalendar {
    /// Oldest first, never empty.
    periods: Vec<PeriodDetails>,
}

impl CycleCalendar {
    pub fn new(periods: &[Period]) -> CycleCalendar {
        let mut periods: Vec<_> = periods.iter().map(|p| p.details.clone()).collect();
        periods.sort_by_key(|p| p.start);
        if periods.is_empty() {
            periods.push(PeriodDetails {
                start: NaiveDate::from_ymd_opt(2000, 1, DEFAULT_RESET_DAY).unwrap(),
                end: None,
                reset_day: DEFAULT_RESET_DAY,
                threshold: LEGACY_THRESHOLD,
                label: None,
            });
        }
        CycleCalendar { periods }
    }

    /// The period that governs `date`. A date in a gap keeps the last period
    /// before it; a date before every period uses the first one.
    fn period_on(&self, date: NaiveDate) -> &PeriodDetails {
        self.periods
            .iter()
            .rev()
            .find(|p| p.start <= date)
            .unwrap_or(&self.periods[0])
    }

    fn cycle_from(&self, start: NaiveDate) -> Cycle {
        let period = self.period_on(start);
        Cycle {
            start,
            end: next_reset(start, period.reset_day) - Days::new(1),
            threshold: period.threshold,
            label: period.label.clone(),
        }
    }

    pub fn cycle_containing(&self, date: NaiveDate) -> Cycle {
        let first = &self.periods[0];
        // Before this point every cycle is a plain month of the first period.
        let anchor = last_reset(first.start, first.reset_day);
        let mut cycle = self.cycle_from(last_reset(date.min(anchor), first.reset_day));
        while cycle.end < date {
            cycle = self.cycle_after(&cycle);
        }
        cycle
    }

    pub fn cycle_after(&self, cycle: &Cycle) -> Cycle {
        self.cycle_from(cycle.end + Days::new(1))
    }

    /// Every cycle that touches `from..=to`, oldest first.
    pub fn cycles_between(&self, from: NaiveDate, to: NaiveDate) -> Vec<Cycle> {
        let mut cycles = Vec::new();
        if from <= to {
            let mut cycle = self.cycle_containing(from);
            while cycle.start <= to {
                let next = self.cycle_after(&cycle);
                cycles.push(cycle);
                cycle = next;
            }
        }
        cycles
    }

    /// The cycles named after a month: the ones that start in it. That is one
    /// cycle, or two in a month where a reset day change adds a short bridge.
    pub fn cycles_in_month(&self, year: i32, month: u32) -> Vec<Cycle> {
        let Some(first) = NaiveDate::from_ymd_opt(year, month, 1) else {
            return Vec::new();
        };
        let last = first + Months::new(1) - Days::new(1);
        let mut cycles = self.cycles_between(first, last);
        cycles.retain(|c| c.start >= first);
        cycles
    }
}

/// The latest reset day on or before `date`. `reset_day` is 1 to 28, so it
/// exists in every month.
fn last_reset(date: NaiveDate, reset_day: u32) -> NaiveDate {
    let this_month = date.with_day(reset_day).expect("reset day is 1 to 28");
    if this_month <= date {
        this_month
    } else {
        this_month - Months::new(1)
    }
}

/// The first reset day strictly after `date`.
fn next_reset(date: NaiveDate, reset_day: u32) -> NaiveDate {
    last_reset(date, reset_day) + Months::new(1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn d(text: &str) -> NaiveDate {
        text.parse().unwrap()
    }

    fn period(start: &str, reset_day: u32, threshold: i64) -> Period {
        Period {
            id: 0,
            details: PeriodDetails {
                start: d(start),
                end: None,
                reset_day,
                threshold: threshold.into(),
                label: None,
            },
        }
    }

    fn spans(cycles: &[Cycle]) -> Vec<(NaiveDate, NaiveDate, i64)> {
        cycles
            .iter()
            .map(|c| (c.start, c.end, c.threshold.try_into().unwrap()))
            .collect()
    }

    #[test]
    fn december_2026_runs_into_january() {
        let cal = CycleCalendar::new(&[period("2024-01-03", 3, 81), period("2026-12-03", 3, 122)]);
        let expected = vec![(d("2026-12-03"), d("2027-01-02"), 122)];
        assert_eq!(spans(&cal.cycles_in_month(2026, 12)), expected);
        for day in ["2026-12-03", "2027-01-01", "2027-01-02"] {
            assert_eq!(spans(&[cal.cycle_containing(d(day))]), expected);
        }
        assert_eq!(cal.cycle_containing(d("2027-01-03")).month(), (2027, 1));
        assert_eq!(
            spans(&[cal.cycle_containing(d("2026-12-02"))]),
            [(d("2026-11-03"), d("2026-12-02"), 81)]
        );
    }

    #[test]
    fn threshold_comes_from_the_cycle_start_date() {
        // New price from the 10th: the cycle that began on the 3rd keeps the old one.
        let cal = CycleCalendar::new(&[period("2026-01-03", 3, 81), period("2026-06-10", 3, 122)]);
        assert_eq!(cal.cycle_containing(d("2026-06-20")).threshold, 81.into());
        assert_eq!(cal.cycle_containing(d("2026-07-03")).threshold, 122.into());
    }

    #[test]
    fn later_reset_day_finishes_the_old_cycle_then_bridges() {
        let cal = CycleCalendar::new(&[period("2026-01-03", 3, 81), period("2026-03-15", 15, 122)]);
        assert_eq!(
            spans(&cal.cycles_between(d("2026-03-03"), d("2026-04-15"))),
            [
                (d("2026-03-03"), d("2026-04-02"), 81),
                (d("2026-04-03"), d("2026-04-14"), 122),
                (d("2026-04-15"), d("2026-05-14"), 122),
            ]
        );
        assert_eq!(cal.cycles_in_month(2026, 3).len(), 1);
        assert_eq!(cal.cycles_in_month(2026, 4).len(), 2);
    }

    #[test]
    fn earlier_reset_day_also_bridges() {
        let cal = CycleCalendar::new(&[period("2026-01-15", 15, 81), period("2026-03-20", 3, 122)]);
        assert_eq!(
            spans(&cal.cycles_between(d("2026-03-15"), d("2026-05-03"))),
            [
                (d("2026-03-15"), d("2026-04-14"), 81),
                (d("2026-04-15"), d("2026-05-02"), 122),
                (d("2026-05-03"), d("2026-06-02"), 122),
            ]
        );
    }

    #[test]
    fn dates_before_the_first_period_use_its_rules() {
        // The seeded period starts on the first trip date, usually mid-cycle.
        let cal = CycleCalendar::new(&[period("2024-01-20", 3, 81)]);
        assert_eq!(
            spans(&cal.cycles_between(d("2023-12-25"), d("2024-01-25"))),
            [
                (d("2023-12-03"), d("2024-01-02"), 81),
                (d("2024-01-03"), d("2024-02-02"), 81)
            ]
        );
    }

    #[test]
    fn no_periods_falls_back_to_the_legacy_rule() {
        let cycle = CycleCalendar::new(&[]).cycle_containing(d("2026-02-02"));
        assert_eq!(spans(&[cycle]), [(d("2026-01-03"), d("2026-02-02"), 81)]);
    }

    proptest! {
        /// Whatever the periods, every date is in exactly one cycle, no cycle
        /// is longer than a month, and every month names at least one cycle.
        #[test]
        fn cycles_never_overlap_or_leave_gaps(
            specs in prop::collection::btree_map(0u64..1500, 1u32..=28, 1..6)
        ) {
            let origin = d("2023-06-01");
            let periods: Vec<_> = specs.iter().enumerate().map(|(i, (offset, reset))| {
                let start = origin + Days::new(*offset);
                period(&start.to_string(), *reset, 80 + i as i64)
            }).collect();
            let cal = CycleCalendar::new(&periods);
            let (from, to) = (d("2023-01-01"), d("2028-12-31"));
            let cycles = cal.cycles_between(from, to);

            prop_assert!(cycles[0].contains(from));
            prop_assert!(cycles.last().unwrap().contains(to));
            for c in &cycles {
                prop_assert!(c.start <= c.end);
                prop_assert!(c.end < c.start + Months::new(1));
                prop_assert_eq!(c.threshold, cal.period_on(c.start).threshold);
            }
            for pair in cycles.windows(2) {
                prop_assert_eq!(pair[0].end + Days::new(1), pair[1].start);
            }
            // Looking a date up directly gives the same answer as walking.
            for date in from.iter_days().take_while(|x| *x <= to).step_by(11) {
                let holding: Vec<_> = cycles.iter().filter(|c| c.contains(date)).cloned().collect();
                prop_assert_eq!(holding, vec![cal.cycle_containing(date)]);
            }
            let mut by_month = Vec::new();
            for year in 2024..=2027 {
                for month in 1..=12 {
                    let named = cal.cycles_in_month(year, month);
                    prop_assert!(!named.is_empty());
                    by_month.extend(named);
                }
            }
            let expected: Vec<_> = cycles.into_iter()
                .filter(|c| (2024..=2027).contains(&c.start.year())).collect();
            prop_assert_eq!(by_month, expected);
        }
    }
}
