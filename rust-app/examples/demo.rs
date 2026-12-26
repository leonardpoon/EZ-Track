//! Makes a database of invented trips, to try the app or take screenshots.
//!
//! `cargo run --example demo` writes `demo.db` in this folder and refuses to
//! touch a file that already exists. Open it by setting `EZTRACK_DB` to it.

use std::path::Path;

use chrono::{Datelike, Days, Local};
use ez_track::db::Db;
use ez_track::model::{Mode, NewTrip, PeriodDetails, TripDetails};

type Ride = (Mode, &'static str, &'static str, &'static str);

const TO_WORK: [Ride; 2] = [
    (Mode::Bus, "Blk 990", "Punggol Int", "1.19"),
    (Mode::Train, "Punggol", "one-north", "1.27"),
];
const HOME: [Ride; 2] = [
    (Mode::Train, "one-north", "Punggol", "2.17"),
    (Mode::Bus, "Punggol Int", "Blk 990", "0.18"),
];
const LUNCH: [Ride; 2] = [
    (Mode::Bus, "Opp one-north Stn", "Holland V", "1.19"),
    (Mode::Bus, "Holland V", "one-north Stn", "1.19"),
];
const OUTINGS: [[Ride; 2]; 4] = [
    [
        (Mode::Train, "Punggol", "HarbourFront", "2.17"),
        (Mode::Train, "HarbourFront", "Punggol", "2.17"),
    ],
    [
        (Mode::Bus, "Punggol Int", "Hougang Ctrl Int", "1.59"),
        (Mode::Bus, "Hougang Ctrl Int", "Punggol Int", "1.59"),
    ],
    [
        (Mode::Train, "Punggol", "Little India", "1.90"),
        (Mode::Train, "Little India", "Punggol", "1.90"),
    ],
    [
        (Mode::Bus, "Blk 990", "Waterway Pt", "1.19"),
        (Mode::Bus, "Waterway Pt", "Blk 990", "1.19"),
    ],
];

fn trips() -> Vec<NewTrip> {
    let today = Local::now().date_naive();
    let mut trips = Vec::new();
    for back in (1..=700).rev() {
        let date = today - Days::new(back);
        // Looks random, but gives the same day the same trips every time.
        let day = u64::from(date.num_days_from_ce().unsigned_abs());
        let luck = (day.wrapping_mul(2_654_435_761) >> 7) % 100;
        // Some months are busier than others.
        let busy =
            [10, 45, 70, 25, 60][(date.year() as usize * 7 + date.month0() as usize * 3) % 5];
        let extra = (day.wrapping_mul(1_597_334_677) >> 9) % 100 < busy;
        let weekend = date.weekday().num_days_from_monday() >= 5;
        let away = date.month() == 6 && (8..=19).contains(&date.day());
        let mut rides: Vec<Ride> = Vec::new();
        if !weekend && !away && luck >= 12 {
            rides.extend(TO_WORK);
            if extra {
                rides.extend(LUNCH);
            }
            if luck >= 80 {
                rides.push((Mode::Train, "one-north", "Bugis", "1.38"));
                rides.push((Mode::Train, "Bugis", "Punggol", "1.79"));
            } else {
                rides.extend(HOME);
            }
        } else if weekend && !away && luck >= 25 {
            rides.extend(OUTINGS[(luck % 4) as usize]);
            if extra {
                rides.extend(OUTINGS[(luck / 4 % 4) as usize]);
            }
        }
        trips.extend(rides.into_iter().map(|(mode, from, to, fare)| NewTrip {
            date,
            details: TripDetails {
                mode,
                from: from.into(),
                to: to.into(),
                fare: fare.parse().unwrap(),
            },
        }));
    }
    trips
}

#[tokio::main]
async fn main() -> ez_track::Result<()> {
    let path = Path::new("demo.db");
    if path.exists() {
        println!("demo.db already exists. Delete it first to make a new one.");
        return Ok(());
    }
    let trips = trips();
    let db = Db::open(path).await?;
    db.ensure_schema().await?;
    db.insert_trips(&trips).await?;
    let period = db.periods().await?.remove(0);
    let details = PeriodDetails {
        start: trips[0].date,
        ..period.details.clone()
    };
    db.update_period(&period, &details).await?;
    db.close().await;
    println!("Wrote {} invented trips to demo.db.", trips.len());
    Ok(())
}
