use std::path::PathBuf;

use rust_xlsxwriter::{ExcelDateTime, Format, Workbook};

/// Writes a workbook shaped like the old monthly spreadsheet, with some rows
/// that must be refused. Returns its path in the temp folder.
pub fn sample_workbook(name: &str) -> PathBuf {
    let date = Format::new().set_num_format("dd-mm-yyyy");
    let day = |d| ExcelDateTime::from_ymd(2026, 12, d).unwrap();
    let mut book = Workbook::new();
    let headings = [
        "Mode of Transport",
        "Starting Location",
        "Ending Location",
        "Total Price",
        "Date",
    ];

    let summary = book.add_worksheet().set_name("Summary").unwrap();
    summary.write(0, 0, "Not trips").unwrap();

    let dec = book.add_worksheet().set_name("Dec 2026").unwrap();
    dec.write(0, 0, "My trips").unwrap(); // a title above the headings
    dec.write_row(2, 0, headings).unwrap();
    let rows: [(&str, &str, &str); 5] = [
        ("Bus", "Clementi", " Dover "),
        ("Train", "Dover", "Buona Vista"),
        ("Bus", "Siglap", "Siglap"),
        ("Taxi", "Home", "Airport"),
        ("Bus", "Clementi", "Dover"),
    ];
    for (i, (mode, from, to)) in rows.into_iter().enumerate() {
        dec.write_row(3 + i as u32, 0, [mode, from, to]).unwrap();
    }
    dec.write(3, 3, 0.1 + 0.89).unwrap(); // 0.99 with float noise
    dec.write_with_format(3, 4, day(23), &date).unwrap();
    dec.write(4, 3, "-").unwrap();
    dec.write(4, 4, "2026-12-26").unwrap(); // a date typed as text
    dec.write(5, 3, 1.19).unwrap();
    dec.write_with_format(5, 4, day(26), &date).unwrap();
    dec.write(6, 3, 20).unwrap();
    dec.write_with_format(6, 4, day(26), &date).unwrap();
    dec.write(7, 3, 1.09).unwrap(); // no date
    dec.write(9, 3, 23.27).unwrap(); // a total under the table

    book.add_worksheet()
        .set_name("Notes")
        .unwrap()
        .write(0, 0, "hello")
        .unwrap();

    let path = std::env::temp_dir().join(format!("eztrack-{}-{name}.xlsx", std::process::id()));
    book.save(&path).unwrap();
    path
}
