//! Prints totals from the database in `.env`, to compare with the Python app.
//! Only reads: it never calls `ensure_schema` or any other write.

use chrono::{Datelike, Local};
use ez_track::config::DbConfig;
use ez_track::cycles::CycleCalendar;
use ez_track::db::Db;
use ez_track::summary::{Totals, by_year, cycle_summary, history};

fn show(name: &str, t: &Totals) {
    println!("{name} {:.2} {} {} {}", t.spent, t.trips(), t.bus, t.train);
}

#[tokio::main]
async fn main() -> ez_track::Result<()> {
    let db = Db::connect(&DbConfig::load()?).await?;
    let (trips, periods) = (db.trips().await?, db.periods().await?);
    db.close().await;

    show("all", &trips.iter().collect());
    for (year, totals) in by_year(&trips) {
        show(&format!("year {year}"), &totals);
    }
    let calendar = CycleCalendar::new(&periods);
    let today = Local::now().date_naive();
    let now = cycle_summary(&trips, calendar.cycle_containing(today));
    show(
        &format!(
            "current {} {} {:.2}",
            now.cycle.start, now.cycle.end, now.cycle.threshold
        ),
        &now.totals,
    );

    let rows = history(&trips, &calendar);
    for row in &rows {
        show(
            &format!(
                "cycle {} {} {:.2}",
                row.cycle.start, row.cycle.end, row.cycle.threshold
            ),
            &row.totals,
        );
    }
    // Facts about the stored data that later screens must cope with.
    println!("# periods {}", periods.len());
    println!(
        "# zero fares {}",
        trips.iter().filter(|t| t.details.fare.is_zero()).count()
    );
    println!(
        "# refused by the form {}",
        trips
            .iter()
            .filter(|t| t.details.validated().is_err())
            .count()
    );
    println!("# latest year {:?}", trips.last().map(|t| t.date.year()));
    Ok(())
}
