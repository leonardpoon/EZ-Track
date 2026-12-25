use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;

use crate::error::{Result, invalid};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Mode {
    Bus,
    Train,
}

impl Mode {
    pub fn as_str(self) -> &'static str {
        match self {
            Mode::Bus => "Bus",
            Mode::Train => "Train",
        }
    }

    pub fn parse(text: &str) -> Option<Mode> {
        match text {
            "Bus" => Some(Mode::Bus),
            "Train" => Some(Mode::Train),
            _ => None,
        }
    }
}

/// The values of a trip that a user types in, without its date.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TripDetails {
    pub mode: Mode,
    pub from: String,
    pub to: String,
    pub fare: Decimal,
}

impl TripDetails {
    /// True for a trip that ends where it began. That is allowed (it costs the
    /// base fare) but rare, so the window asks "is this right?" first.
    pub fn same_place(&self) -> bool {
        self.from.trim().to_lowercase() == self.to.trim().to_lowercase()
    }

    /// Trims the place names and checks every rule for a new or changed trip.
    pub fn validated(&self) -> Result<TripDetails> {
        let from = self.from.trim();
        let to = self.to.trim();
        if from.is_empty() || to.is_empty() {
            return invalid("Enter both a From and a To place.");
        }
        if from.chars().count() > 255 || to.chars().count() > 255 {
            return invalid("Place names can be at most 255 characters.");
        }
        // Zero is allowed on purpose: free transfers, and "-" fares from Excel.
        if self.fare.is_sign_negative() && !self.fare.is_zero() {
            return invalid("The fare cannot be negative.");
        }
        check_money(self.fare, "The fare")?;
        Ok(TripDetails {
            mode: self.mode,
            from: from.into(),
            to: to.into(),
            fare: self.fare,
        })
    }
}

/// Rejects amounts that DECIMAL(10,2) would silently round or refuse.
fn check_money(amount: Decimal, what: &str) -> Result<()> {
    if amount.normalize().scale() > 2 {
        return invalid(format!("{what} can have at most 2 decimal places."));
    }
    if amount >= Decimal::from(100_000_000) {
        return invalid(format!("{what} is too large."));
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trip {
    /// Database id. Orders trips within a day; never shown to the user.
    pub id: i32,
    /// Rank by (date, id), starting at 1. This is the trip number to show.
    pub number: usize,
    pub date: NaiveDate,
    pub details: TripDetails,
    pub created_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewTrip {
    pub date: NaiveDate,
    pub details: TripDetails,
}

/// One row of a day being edited. `id` is None for a trip that is not saved yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DayEntry {
    pub id: Option<i32>,
    pub details: TripDetails,
}

/// A whole day to save: how it was loaded, and how it should become.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DayChange {
    pub date: NaiveDate,
    pub original: Vec<DayEntry>,
    pub entries: Vec<DayEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeriodDetails {
    pub start: NaiveDate,
    /// None means active.
    pub end: Option<NaiveDate>,
    pub reset_day: u32,
    pub threshold: Decimal,
    pub label: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Period {
    pub id: i32,
    pub details: PeriodDetails,
}

impl PeriodDetails {
    pub fn validated(&self) -> Result<PeriodDetails> {
        if !(1..=28).contains(&self.reset_day) {
            return invalid("The reset day must be from 1 to 28.");
        }
        if self.threshold <= Decimal::ZERO {
            return invalid("The threshold must be above 0.");
        }
        check_money(self.threshold, "The threshold")?;
        if self.end.is_some_and(|end| end < self.start) {
            return invalid("The end date cannot be before the start date.");
        }
        let label = self
            .label
            .as_deref()
            .map(str::trim)
            .filter(|l| !l.is_empty());
        if label.is_some_and(|l| l.chars().count() > 255) {
            return invalid("The label can be at most 255 characters.");
        }
        Ok(PeriodDetails {
            label: label.map(Into::into),
            ..self.clone()
        })
    }

    pub fn overlaps(&self, other: &PeriodDetails) -> bool {
        let end = |p: &PeriodDetails| p.end.unwrap_or(NaiveDate::MAX);
        self.start <= end(other) && other.start <= end(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn trip(from: &str, to: &str, fare: &str) -> TripDetails {
        TripDetails {
            mode: Mode::Bus,
            from: from.into(),
            to: to.into(),
            fare: fare.parse().unwrap(),
        }
    }

    #[test]
    fn trip_rules() {
        assert_eq!(
            trip(" Clementi ", "Dover", "0.99")
                .validated()
                .unwrap()
                .from,
            "Clementi"
        );
        assert!(
            trip("Clementi", "Dover", "0").validated().is_ok(),
            "free trips are allowed"
        );
        assert!(trip("Clementi", "Dover", "1.190").validated().is_ok());
        assert!(trip("Clementi", "Dover", "-0.01").validated().is_err());
        assert!(trip("Clementi", "Dover", "1.195").validated().is_err());
        assert!(trip("Clementi", "Dover", "100000000").validated().is_err());
        assert!(trip("Clementi", "  ", "1").validated().is_err());
        let loop_trip = trip("Siglap", "siglap ", "1.19");
        assert!(loop_trip.same_place() && loop_trip.validated().is_ok());
        assert!(!trip("Siglap", "Dover", "1.19").same_place());
    }

    #[test]
    fn period_rules() {
        let day = |d| NaiveDate::from_ymd_opt(2026, 3, d).unwrap();
        let base = PeriodDetails {
            start: day(10),
            end: None,
            reset_day: 28,
            threshold: 122.into(),
            label: Some("  ".into()),
        };
        assert_eq!(base.validated().unwrap().label, None);
        for reset_day in [0, 29] {
            assert!(
                PeriodDetails {
                    reset_day,
                    ..base.clone()
                }
                .validated()
                .is_err()
            );
        }
        assert!(
            PeriodDetails {
                threshold: 0.into(),
                ..base.clone()
            }
            .validated()
            .is_err()
        );
        assert!(
            PeriodDetails {
                end: Some(day(9)),
                ..base.clone()
            }
            .validated()
            .is_err()
        );

        let before = |end| PeriodDetails {
            start: day(1),
            end: Some(day(end)),
            ..base.clone()
        };
        assert!(before(10).overlaps(&base));
        assert!(!before(9).overlaps(&base));
        assert!(!base.overlaps(&before(9)));
    }
}
