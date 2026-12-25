//! Reads a real Excel file.

mod common;

use ez_track::files::read_workbook;
use ez_track::model::Mode;

#[test]
fn a_workbook_gives_its_trips_and_says_what_it_skipped() {
    let path = common::sample_workbook("files");
    let book = read_workbook(&path).unwrap();
    std::fs::remove_file(&path).unwrap();

    let found: Vec<_> = book
        .trips
        .iter()
        .map(|t| {
            let d = &t.details;
            (
                d.mode,
                d.from.as_str(),
                d.to.as_str(),
                d.fare.to_string(),
                t.date.to_string(),
            )
        })
        .collect();
    let row = |mode, from, to, fare: &str, date: &str| (mode, from, to, fare.into(), date.into());
    assert_eq!(
        found,
        [
            row(Mode::Bus, "Clementi", "Dover", "0.99", "2026-12-23"),
            row(Mode::Train, "Dover", "Buona Vista", "0", "2026-12-26"),
            row(Mode::Bus, "Siglap", "Siglap", "1.19", "2026-12-26"),
        ]
    );
    let skipped: Vec<_> = book
        .skipped
        .iter()
        .map(|(a, b)| (a.as_str(), b.as_str()))
        .collect();
    assert_eq!(
        skipped,
        [
            ("Dec 2026, row 7", "the mode is \"Taxi\", not Bus or Train"),
            ("Dec 2026, row 8", "the date is missing or not a date"),
            ("Notes", "no \"Mode of Transport\" heading in column A"),
        ]
    );
}

#[test]
fn other_files_are_refused() {
    let folder = std::env::temp_dir();
    assert!(read_workbook(&folder.join("trips.csv")).is_err());
    assert!(read_workbook(&folder.join("eztrack-missing.xlsx")).is_err());
}
