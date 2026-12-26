//! Excel import and CSV export, without any window code.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs::File;
use std::io::BufReader;
use std::path::Path;

use calamine::{Data as Cell, Range, Reader, Xlsx};
use chrono::{Datelike, NaiveDate};
use rust_decimal::prelude::FromPrimitive;
use rust_decimal::{Decimal, RoundingStrategy};

use crate::cycles::CycleCalendar;
use crate::error::{Error, Result, invalid};
use crate::model::{Mode, NewTrip, Trip, TripDetails};
use crate::names;

const HEADER: &str = "Mode of Transport";
const SKIP_SHEETS: [&str; 4] = ["data entry", "summary", "overview", "dashboard"];

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Workbook {
    pub trips: Vec<NewTrip>,
    /// (where, why) for every row or sheet that was left out.
    pub skipped: Vec<(String, String)>,
}

/// Reads every monthly sheet of an .xlsx or .xlsm file. Writes nothing.
pub fn read_workbook(path: &Path) -> Result<Workbook> {
    let extension = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();
    if !["xlsx", "xlsm"].contains(&extension.as_str()) {
        return invalid("Only .xlsx and .xlsm files can be imported.");
    }
    let open = |e: String| Error::Invalid(format!("Could not open the file: {e}"));
    let mut book: Xlsx<BufReader<File>> =
        calamine::open_workbook(path).map_err(|e: calamine::XlsxError| open(e.to_string()))?;
    let mut result = Workbook::default();
    for sheet in book.sheet_names() {
        if SKIP_SHEETS.contains(&sheet.to_lowercase().as_str()) {
            continue;
        }
        let range = book
            .worksheet_range(&sheet)
            .map_err(|e| open(e.to_string()))?;
        read_sheet(&sheet, &range, &mut result);
    }
    Ok(result)
}

fn read_sheet(sheet: &str, range: &Range<Cell>, result: &mut Workbook) {
    let (Some((top, _)), Some((bottom, _))) = (range.start(), range.end()) else {
        return; // an empty sheet
    };
    let text = |row, column| match range.get_value((row, column)) {
        Some(cell) => cell.to_string().trim().to_string(),
        None => String::new(),
    };
    let Some(header) = (top..=bottom).find(|&row| text(row, 0) == HEADER) else {
        result
            .skipped
            .push((sheet.into(), format!("no \"{HEADER}\" heading in column A")));
        return;
    };
    for row in header + 1..=bottom {
        let (mode, from, to) = (text(row, 0), text(row, 1), text(row, 2));
        if mode.is_empty() && from.is_empty() && to.is_empty() {
            continue; // spare rows, which may still hold formulas
        }
        let trip = Mode::parse(&mode)
            .ok_or_else(|| format!("the mode is \"{mode}\", not Bus or Train"))
            .and_then(|mode| {
                let fare = read_fare(range.get_value((row, 3)))?;
                let date = read_date(range.get_value((row, 4)))?;
                let details = TripDetails {
                    mode,
                    from,
                    to,
                    fare,
                }
                .validated();
                Ok(NewTrip {
                    date,
                    details: details.map_err(|e| e.to_string())?,
                })
            });
        match trip {
            Ok(trip) => result.trips.push(trip),
            // Rows are numbered as Excel shows them.
            Err(why) => result
                .skipped
                .push((format!("{sheet}, row {}", row + 1), why)),
        }
    }
}

fn read_fare(cell: Option<&Cell>) -> std::result::Result<Decimal, String> {
    let fare = match cell {
        Some(Cell::Float(value)) => Decimal::from_f64(*value),
        Some(Cell::Int(value)) => Some(Decimal::from(*value)),
        Some(Cell::String(text)) if text.trim() == "-" => Some(Decimal::ZERO),
        Some(Cell::String(text)) => text.trim().trim_start_matches('$').parse().ok(),
        _ => None,
    };
    // Excel stores 1.09 as 1.0900000000000001; the database keeps 2 places.
    fare.map(|f| f.round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero))
        .ok_or_else(|| "the fare is not a number".into())
}

fn read_date(cell: Option<&Cell>) -> std::result::Result<NaiveDate, String> {
    let date = match cell {
        Some(Cell::DateTime(value)) => value.as_datetime().map(|d| d.date()),
        Some(Cell::DateTimeIso(text)) => text.get(..10).and_then(|d| d.parse().ok()),
        Some(Cell::String(text)) => text.trim().parse().ok(),
        _ => None,
    };
    date.filter(|d| (2000..2100).contains(&d.year()))
        .ok_or_else(|| "the date is missing or not a date".into())
}

/// Which of the new trips look already saved: same date, mode, places and fare.
/// Two equal trips on a day need two saved ones to both count. Other spellings
/// of a place count as the same place.
pub fn already_saved(new: &[NewTrip], saved: &[Trip]) -> Vec<bool> {
    let dates: HashSet<NaiveDate> = new.iter().map(|t| t.date).collect();
    let same = |date: NaiveDate, d: &TripDetails| {
        (date, d.mode, names::key(&d.from), names::key(&d.to), d.fare)
    };
    let mut left = HashMap::<_, usize>::new();
    for trip in saved.iter().filter(|t| dates.contains(&t.date)) {
        *left.entry(same(trip.date, &trip.details)).or_default() += 1;
    }
    new.iter()
        .map(|trip| match left.get_mut(&same(trip.date, &trip.details)) {
            Some(n) if *n > 0 => {
                *n -= 1;
                true
            }
            _ => false,
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scope {
    AllTime,
    /// (year, month). A month is every cycle that starts in it.
    Months(BTreeSet<(i32, u32)>),
    /// 1 Jan to 31 Dec.
    Years(BTreeSet<i32>),
}

/// The trips in a scope, oldest first. `trips` must be in (date, id) order.
pub fn in_scope<'a>(trips: &'a [Trip], calendar: &CycleCalendar, scope: &Scope) -> Vec<&'a Trip> {
    let spans: Vec<(NaiveDate, NaiveDate)> = match scope {
        Scope::AllTime => return trips.iter().collect(),
        Scope::Years(years) => {
            return trips
                .iter()
                .filter(|t| years.contains(&t.date.year()))
                .collect();
        }
        Scope::Months(months) => months
            .iter()
            .flat_map(|&(year, month)| calendar.cycles_in_month(year, month))
            .map(|cycle| (cycle.start, cycle.end))
            .collect(),
    };
    trips
        .iter()
        .filter(|t| spans.iter().any(|(a, b)| *a <= t.date && t.date <= *b))
        .collect()
}

/// The CSV file's contents: same columns, line ends and UTF-8 mark as the CLI,
/// so Excel opens it with the right characters.
pub fn to_csv(trips: &[&Trip]) -> Result<Vec<u8>> {
    let fail = |e: String| Error::Invalid(format!("Could not make the CSV: {e}"));
    let mut writer = csv::WriterBuilder::new()
        .terminator(csv::Terminator::CRLF)
        .from_writer("\u{feff}".as_bytes().to_vec());
    writer
        .write_record([
            HEADER,
            "Starting Location",
            "Ending Location",
            "Total Price",
            "Date",
        ])
        .map_err(|e| fail(e.to_string()))?;
    for trip in trips {
        let d = &trip.details;
        let (fare, date) = (format!("{:.2}", d.fare), trip.date.to_string());
        writer
            .write_record([d.mode.as_str(), &d.from, &d.to, &fare, &date])
            .map_err(|e| fail(e.to_string()))?;
    }
    writer.into_inner().map_err(|e| fail(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn trip(date: &str, from: &str, fare: &str) -> Trip {
        Trip {
            id: 1,
            number: 1,
            date: date.parse().unwrap(),
            details: TripDetails {
                mode: Mode::Bus,
                from: from.into(),
                to: "Dover".into(),
                fare: fare.parse().unwrap(),
            },
            created_at: None,
        }
    }

    #[test]
    fn months_are_cycles_and_years_are_calendar_years() {
        let trips = [
            trip("2026-12-02", "A", "1"),
            trip("2026-12-03", "B", "1"),
            trip("2027-01-01", "C", "1"),
            trip("2027-01-03", "D", "1"),
        ];
        let calendar = CycleCalendar::new(&[]);
        let names = |scope| {
            let found = in_scope(&trips, &calendar, &scope);
            found
                .iter()
                .map(|t| t.details.from.clone())
                .collect::<String>()
        };
        assert_eq!(names(Scope::Months([(2026, 12)].into())), "BC");
        assert_eq!(names(Scope::Months([(2026, 11), (2027, 1)].into())), "AD");
        assert_eq!(names(Scope::Years([2027].into())), "CD");
        assert_eq!(names(Scope::AllTime), "ABCD");
        assert_eq!(names(Scope::Months(BTreeSet::new())), "");
    }

    #[test]
    fn csv_matches_the_cli_format() {
        let trips = [trip("2026-12-02", "Opp Blk 5, \"The Mall\" 金文泰", "0.9")];
        let bytes = to_csv(&[&trips[0]]).unwrap();
        let expected = "\u{feff}Mode of Transport,Starting Location,Ending Location,Total Price,Date\r\n\
             Bus,\"Opp Blk 5, \"\"The Mall\"\" 金文泰\",Dover,0.90,2026-12-02\r\n";
        assert_eq!(String::from_utf8(bytes).unwrap(), expected);
    }

    #[test]
    fn repeats_are_matched_one_for_one() {
        let saved = [
            trip("2026-12-02", "A", "1.00"),
            trip("2026-12-03", "A", "1"),
        ];
        let new = |t: Trip| NewTrip {
            date: t.date,
            details: t.details,
        };
        let file = [
            new(trip("2026-12-02", "A", "1")),
            new(trip("2026-12-02", "A", "1")),
            new(trip("2026-12-02", "A", "1.10")),
        ];
        assert_eq!(already_saved(&file, &saved), [true, false, false]);
    }
}
