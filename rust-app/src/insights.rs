//! Dashboard figures worked out from the loaded trips.

use std::collections::{BTreeMap, HashMap};

use chrono::{Datelike, NaiveDate};
use rust_decimal::{Decimal, RoundingStrategy};

use crate::model::{Mode, Trip};
use crate::store::DayTotal;
use crate::summary::{CycleSummary, Totals};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Route {
    pub mode: Mode,
    pub from: String,
    pub to: String,
    pub trips: usize,
}

/// The most travelled routes. Bus and train on the same route count apart.
pub fn top_routes(trips: &[Trip], limit: usize) -> Vec<Route> {
    let mut counts = HashMap::<(Mode, &str, &str), usize>::new();
    for trip in trips {
        let d = &trip.details;
        *counts.entry((d.mode, &d.from, &d.to)).or_default() += 1;
    }
    let mut routes: Vec<Route> = counts
        .into_iter()
        .map(|((mode, from, to), trips)| Route {
            mode,
            from: from.into(),
            to: to.into(),
            trips,
        })
        .collect();
    routes.sort_by(|a, b| {
        b.trips
            .cmp(&a.trips)
            .then_with(|| (&a.from, &a.to).cmp(&(&b.from, &b.to)))
    });
    routes.truncate(limit);
    routes
}

/// The days with the highest spending; more trips, then newer, wins a tie.
pub fn top_days<'a>(days: impl Iterator<Item = &'a DayTotal>, limit: usize) -> Vec<DayTotal> {
    let mut days: Vec<DayTotal> = days.cloned().collect();
    days.sort_by_key(|d| std::cmp::Reverse((d.spent, d.trips, d.date)));
    days.truncate(limit);
    days
}

/// Spending per calendar month, for comparing years. None: no trips that month.
pub fn months_by_year(trips: &[Trip]) -> BTreeMap<i32, [Option<Decimal>; 12]> {
    let mut years = BTreeMap::<i32, [Option<Decimal>; 12]>::new();
    for trip in trips {
        let month = &mut years.entry(trip.date.year()).or_default()[trip.date.month0() as usize];
        *month = Some(month.unwrap_or_default() + trip.details.fare);
    }
    years
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Overall {
    pub totals: Totals,
    /// How far each covered cycle went past its target, added up.
    pub saved: Decimal,
    pub covered: usize,
    pub cycles: usize,
}

impl Overall {
    pub fn new(history: &[CycleSummary], trips: &[Trip]) -> Overall {
        let covered = || history.iter().filter(|c| c.profit() >= Decimal::ZERO);
        Overall {
            totals: trips.iter().collect(),
            saved: covered().map(CycleSummary::profit).sum(),
            covered: covered().count(),
            cycles: history.len(),
        }
    }

    pub fn average(&self) -> Decimal {
        let average = self.totals.spent / Decimal::from(self.cycles.max(1));
        average.round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero)
    }
}

/// 0 for no spending, then 1 to 4 by quarter of the highest day.
pub fn heat_level(spent: Decimal, highest: Decimal) -> usize {
    if spent <= Decimal::ZERO || highest <= Decimal::ZERO {
        return 0;
    }
    let quarters = spent * Decimal::from(4) / highest;
    (1..=3)
        .find(|level| quarters <= Decimal::from(*level))
        .unwrap_or(4)
}

/// First and last day of the heatmap: a calendar year, or the 365 days up to
/// the last trip.
pub fn heat_range(year: Option<i32>, last_trip: NaiveDate) -> (NaiveDate, NaiveDate) {
    let day = |y, m, d| NaiveDate::from_ymd_opt(y, m, d).unwrap();
    match year {
        Some(year) => (day(year, 1, 1), day(year, 12, 31)),
        None => (last_trip - chrono::Days::new(364), last_trip),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cycles::CycleCalendar;
    use crate::model::TripDetails;
    use crate::summary::history;

    fn trip(date: &str, mode: Mode, from: &str, fare: &str) -> Trip {
        let details = TripDetails {
            mode,
            from: from.into(),
            to: "Z".into(),
            fare: fare.parse().unwrap(),
        };
        Trip {
            id: 1,
            number: 1,
            date: date.parse().unwrap(),
            details,
            created_at: None,
        }
    }

    #[test]
    fn overall_counts_only_covered_cycles_as_saved() {
        let trips = [
            trip("2026-11-03", Mode::Bus, "A", "91"),   // covered by 10
            trip("2026-12-03", Mode::Bus, "A", "20"),   // 61 short
            trip("2027-01-03", Mode::Train, "A", "81"), // exactly covered
        ];
        let overall = Overall::new(&history(&trips, &CycleCalendar::new(&[])), &trips);
        assert_eq!(
            (overall.saved, overall.covered, overall.cycles),
            (10.into(), 2, 3)
        );
        assert_eq!(overall.average(), 64.into());
        assert_eq!(Overall::default().average(), Decimal::ZERO);
    }

    #[test]
    fn routes_split_by_mode_and_months_by_calendar() {
        let trips = [
            trip("2026-12-31", Mode::Bus, "A", "1"),
            trip("2026-12-31", Mode::Bus, "A", "2"),
            trip("2027-01-01", Mode::Train, "A", "4"),
        ];
        let routes = top_routes(&trips, 5);
        assert_eq!(
            routes.iter().map(|r| (r.mode, r.trips)).collect::<Vec<_>>(),
            [(Mode::Bus, 2), (Mode::Train, 1)]
        );
        let years = months_by_year(&trips);
        assert_eq!(years[&2026][11], Some(3.into()));
        assert_eq!((years[&2027][0], years[&2027][1]), (Some(4.into()), None));
    }

    #[test]
    fn heat_levels_are_quarters_of_the_highest_day() {
        let level = |s: &str| heat_level(s.parse().unwrap(), 8.into());
        let got = ["0", "0.01", "2", "2.01", "4", "6", "6.01", "8"].map(level);
        assert_eq!(got, [0, 1, 1, 2, 2, 3, 4, 4]);
        assert_eq!(heat_level(Decimal::ZERO, Decimal::ZERO), 0);
    }
}
