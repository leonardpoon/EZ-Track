//! Totals per cycle, per year and overall, worked out from loaded trips.

use std::collections::BTreeMap;

use chrono::Datelike;
use rust_decimal::Decimal;

use crate::cycles::{Cycle, CycleCalendar};
use crate::model::{Mode, Trip};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Totals {
    pub spent: Decimal,
    pub bus: usize,
    pub train: usize,
}

impl Totals {
    pub fn trips(&self) -> usize {
        self.bus + self.train
    }

    fn add(&mut self, trip: &Trip) {
        self.spent += trip.details.fare;
        match trip.details.mode {
            Mode::Bus => self.bus += 1,
            Mode::Train => self.train += 1,
        }
    }
}

impl<'a> FromIterator<&'a Trip> for Totals {
    fn from_iter<I: IntoIterator<Item = &'a Trip>>(trips: I) -> Totals {
        let mut totals = Totals::default();
        trips.into_iter().for_each(|t| totals.add(t));
        totals
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CycleSummary {
    pub cycle: Cycle,
    pub totals: Totals,
}

impl CycleSummary {
    /// Above zero: the concession paid for itself. Below zero: still needed.
    pub fn profit(&self) -> Decimal {
        self.totals.spent - self.cycle.threshold
    }
}

pub fn cycle_summary(trips: &[Trip], cycle: Cycle) -> CycleSummary {
    let totals = trips.iter().filter(|t| cycle.contains(t.date)).collect();
    CycleSummary { cycle, totals }
}

/// One row per cycle that has trips, oldest first.
/// `trips` must be in (date, id) order, as the database layer returns them.
pub fn history(trips: &[Trip], calendar: &CycleCalendar) -> Vec<CycleSummary> {
    let mut rows: Vec<CycleSummary> = Vec::new();
    for trip in trips {
        if !rows.last().is_some_and(|row| row.cycle.contains(trip.date)) {
            let cycle = calendar.cycle_containing(trip.date);
            rows.push(CycleSummary {
                cycle,
                totals: Totals::default(),
            });
        }
        rows.last_mut().unwrap().totals.add(trip);
    }
    rows
}

/// Totals by calendar year: 1 Jan to 31 Dec, whatever the cycle.
pub fn by_year(trips: &[Trip]) -> BTreeMap<i32, Totals> {
    let mut years = BTreeMap::<i32, Totals>::new();
    for trip in trips {
        years.entry(trip.date.year()).or_default().add(trip);
    }
    years
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::TripDetails;

    fn trip(date: &str, mode: Mode, fare: &str) -> Trip {
        Trip {
            id: 1,
            number: 1,
            date: date.parse().unwrap(),
            details: TripDetails {
                mode,
                from: "A".into(),
                to: "B".into(),
                fare: fare.parse().unwrap(),
            },
            created_at: None,
        }
    }

    #[test]
    fn new_year_trip_is_in_the_december_cycle_but_the_new_year() {
        let trips = [
            trip("2026-12-02", Mode::Bus, "0.10"),
            trip("2026-12-31", Mode::Bus, "0.20"),
            trip("2027-01-01", Mode::Train, "85.10"),
        ];
        let rows = history(&trips, &CycleCalendar::new(&[]));
        assert_eq!(
            rows.iter().map(|r| r.cycle.month()).collect::<Vec<_>>(),
            [(2026, 11), (2026, 12)]
        );
        assert_eq!(rows[1].totals.trips(), 2);
        assert_eq!(rows[1].profit(), "4.30".parse().unwrap());
        assert_eq!(rows[1], cycle_summary(&trips, rows[1].cycle.clone()));

        let years = by_year(&trips);
        assert_eq!(years[&2026].spent, "0.30".parse().unwrap());
        assert_eq!(years[&2027].train, 1);
    }
}
