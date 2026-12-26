//! Tests against a real, throwaway database. They only ever connect to
//! 127.0.0.1 and never read `.env`, so they cannot touch real trips.
//! See README.md for how to start the databases.

use std::sync::atomic::{AtomicU32, Ordering};

use chrono::NaiveDate;
use ez_track::Error;
use ez_track::config::DbConfig;
use ez_track::db::Db;
use ez_track::model::{DayChange, DayEntry, Mode, NewTrip, PeriodDetails, Trip, TripDetails};
use ez_track::store::{Backend, Reply, Request};
use sqlx::{AssertSqlSafe, Connection, MySqlConnection};

struct TestDb {
    db: Db,
    config: DbConfig,
}

fn config(database: &str) -> DbConfig {
    let var = |key: &str, default: &str| std::env::var(key).unwrap_or(default.into());
    DbConfig {
        host: "127.0.0.1".into(),
        port: var("EZTRACK_TEST_PORT", "33306").parse().unwrap(),
        user: "root".into(),
        password: var("EZTRACK_TEST_PASSWORD", "test"),
        database: database.into(),
        ssl: false,
        ssl_ca: None,
    }
}

impl TestDb {
    async fn new() -> TestDb {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let n = COUNT.fetch_add(1, Ordering::Relaxed);
        let config = config(&format!("eztrack_test_{}_{n}", std::process::id()));
        let mut admin = MySqlConnection::connect(&url("mysql")).await.unwrap();
        run(&mut admin, format!("CREATE DATABASE {}", config.database)).await;
        let db = Db::connect(&config).await.unwrap();
        TestDb { db, config }
    }

    /// A second connection, standing in for another computer.
    async fn raw(&self) -> MySqlConnection {
        MySqlConnection::connect(&url(&self.config.database))
            .await
            .unwrap()
    }

    async fn drop(self) {
        run(
            &mut self.raw().await,
            format!("DROP DATABASE {}", self.config.database),
        )
        .await;
        self.db.close().await;
    }

    async fn day(&self, date: NaiveDate) -> Vec<Trip> {
        self.db
            .trips()
            .await
            .unwrap()
            .into_iter()
            .filter(|t| t.date == date)
            .collect()
    }
}

fn url(database: &str) -> String {
    let c = config(database);
    format!(
        "mysql://{}:{}@{}:{}/{database}",
        c.user, c.password, c.host, c.port
    )
}

async fn run(conn: &mut MySqlConnection, sql: String) {
    sqlx::query(AssertSqlSafe(sql)).execute(conn).await.unwrap();
}

fn d(text: &str) -> NaiveDate {
    text.parse().unwrap()
}

fn ride(from: &str, to: &str, fare: &str) -> TripDetails {
    TripDetails {
        mode: Mode::Bus,
        from: from.into(),
        to: to.into(),
        fare: fare.parse().unwrap(),
    }
}

fn entries(trips: &[Trip]) -> Vec<DayEntry> {
    trips
        .iter()
        .map(|t| DayEntry {
            id: Some(t.id),
            details: t.details.clone(),
        })
        .collect()
}

fn period(start: &str, label: Option<String>) -> PeriodDetails {
    PeriodDetails {
        start: d(start),
        end: None,
        reset_day: 3,
        threshold: 122.into(),
        label,
    }
}

fn added(details: TripDetails) -> DayEntry {
    DayEntry { id: None, details }
}

fn route(trips: &[Trip]) -> Vec<&str> {
    trips.iter().map(|t| t.details.from.as_str()).collect()
}

#[tokio::test]
#[ignore = "needs a local test database"]
async fn schema_seeds_one_legacy_period_from_the_first_trip() {
    let t = TestDb::new().await;
    t.db.ensure_schema().await.unwrap();
    run(&mut t.raw().await, "DELETE FROM concession_periods".into()).await;
    t.db.insert_trips(&[
        NewTrip {
            date: d("2024-05-09"),
            details: ride("A", "B", "1"),
        },
        NewTrip {
            date: d("2024-01-20"),
            details: ride("A", "B", "1"),
        },
    ])
    .await
    .unwrap();

    t.db.ensure_schema().await.unwrap();
    t.db.ensure_schema().await.unwrap();
    let periods = t.db.periods().await.unwrap();
    assert_eq!(periods.len(), 1);
    let p = &periods[0].details;
    assert_eq!((p.start, p.end, p.reset_day), (d("2024-01-20"), None, 3));
    assert_eq!(p.threshold, "81.00".parse().unwrap());
    assert_eq!(p.label.as_deref(), Some("Legacy concession"));
    t.drop().await;
}

#[tokio::test]
#[ignore = "needs a local test database"]
async fn trips_have_no_row_limit_and_are_numbered_by_date() {
    let t = TestDb::new().await;
    t.db.ensure_schema().await.unwrap();
    let day = d("2026-02-10");
    let mut trips: Vec<_> = (0..1200)
        .map(|i| NewTrip {
            date: day,
            details: ride(&format!("Stop {i}"), "Clementi 金文泰", "1.09"),
        })
        .collect();
    trips.push(NewTrip {
        date: d("2026-01-01"),
        details: ride("Oldest", "B", "0"),
    });
    assert_eq!(t.db.insert_trips(&trips).await.unwrap(), 1201);

    let loaded = t.db.trips().await.unwrap();
    assert_eq!(loaded.len(), 1201);
    assert_eq!(
        (loaded[0].number, loaded[0].details.from.as_str()),
        (1, "Oldest")
    );
    for (i, trip) in loaded[1..].iter().enumerate() {
        assert_eq!((trip.number, &trip.details), (i + 2, &trips[i].details));
    }

    // One bad trip stops the whole batch.
    let bad = [
        trips[0].clone(),
        NewTrip {
            date: day,
            details: ride("A", "B", "-1"),
        },
    ];
    assert!(matches!(
        t.db.insert_trips(&bad).await,
        Err(Error::Invalid(_))
    ));
    assert_eq!(t.db.trips().await.unwrap().len(), 1201);
    t.drop().await;
}

#[tokio::test]
#[ignore = "needs a local test database"]
async fn save_day_inserts_edits_deletes_and_reorders_together() {
    let t = TestDb::new().await;
    t.db.ensure_schema().await.unwrap();
    let day = d("2026-12-24");
    let neighbour = NewTrip {
        date: d("2026-12-25"),
        details: ride("Other", "Day", "2"),
    };

    let first = [
        added(ride("A", "x", "1")),
        added(ride("B", "x", "2")),
        added(ride("C", "x", "3")),
    ];
    t.db.save_day(day, &[], &first).await.unwrap();
    t.db.insert_trips(&[neighbour]).await.unwrap();
    let before = t.day(day).await;
    assert_eq!(route(&before), ["A", "B", "C"]);

    // Delete B, change C, move it first, and add a missed trip in the middle.
    let old = entries(&before);
    let mut c = old[2].clone();
    c.details.fare = "9.99".parse().unwrap();
    let new = [c, added(ride(" Missed ", "x", "0")), old[0].clone()];
    t.db.save_day(day, &old, &new).await.unwrap();

    let after = t.day(day).await;
    assert_eq!(route(&after), ["C", "Missed", "A"]);
    assert_eq!(after[0].details.fare, "9.99".parse().unwrap());
    assert_eq!(
        after.iter().map(|t| t.number).collect::<Vec<_>>(),
        [1, 2, 3]
    );
    assert_eq!(route(&t.day(d("2026-12-25")).await), ["Other"]);

    t.db.save_day(day, &entries(&after), &[]).await.unwrap();
    assert!(t.day(day).await.is_empty());
    t.drop().await;
}

#[tokio::test]
#[ignore = "needs a local test database"]
async fn save_day_keeps_order_when_a_new_id_is_lower() {
    // TiDB hands out ids in blocks per server, so this can really happen.
    let t = TestDb::new().await;
    t.db.ensure_schema().await.unwrap();
    let mut raw = t.raw().await;
    let version: String = sqlx::query_scalar("SELECT VERSION()")
        .fetch_one(&mut raw)
        .await
        .unwrap();
    if !version.contains("TiDB") {
        println!("skipped: MySQL never hands out a lower id");
        return t.drop().await;
    }
    let day = d("2026-12-24");
    run(
        &mut raw,
        "INSERT INTO trips VALUES (900, 'Bus', 'First', 'x', 1, '2026-12-24', NOW())".into(),
    )
    .await;
    run(
        &mut raw,
        "ALTER TABLE trips FORCE AUTO_INCREMENT = 5".into(),
    )
    .await;

    let old = entries(&t.day(day).await);
    let mut new = old.clone();
    new.push(added(ride("Second", "x", "1")));
    t.db.save_day(day, &old, &new).await.unwrap();
    let after = t.day(day).await;
    assert_eq!(route(&after), ["First", "Second"]);
    assert!(after[0].id < 900, "the test must really produce a lower id");
    t.drop().await;
}

#[tokio::test]
#[ignore = "needs a local test database"]
async fn save_day_refuses_stale_or_invalid_input_and_writes_nothing() {
    let t = TestDb::new().await;
    t.db.ensure_schema().await.unwrap();
    let day = d("2026-12-24");
    t.db.save_day(
        day,
        &[],
        &[added(ride("A", "x", "1")), added(ride("B", "x", "2"))],
    )
    .await
    .unwrap();
    let loaded = t.day(day).await;
    let old = entries(&loaded);

    let mut invalid = old.clone();
    invalid.remove(0);
    invalid.push(added(ride("New", "x", "-1")));
    assert!(matches!(
        t.db.save_day(day, &old, &invalid).await,
        Err(Error::Invalid(_))
    ));
    let twice = [old[0].clone(), old[0].clone()];
    assert!(matches!(
        t.db.save_day(day, &old, &twice).await,
        Err(Error::Invalid(_))
    ));
    assert_eq!(t.day(day).await, loaded);

    // Another computer adds a trip after this day was loaded.
    t.db.insert_trips(&[NewTrip {
        date: day,
        details: ride("Elsewhere", "x", "3"),
    }])
    .await
    .unwrap();
    assert!(matches!(
        t.db.save_day(day, &old, &old[..1]).await,
        Err(Error::Conflict)
    ));
    assert_eq!(route(&t.day(day).await), ["A", "B", "Elsewhere"]);

    // Logging onto a day that turns out to have trips is caught too.
    let log = [added(ride("A", "x", "1"))];
    assert!(matches!(
        t.db.save_day(day, &[], &log).await,
        Err(Error::Conflict)
    ));
    t.drop().await;
}

#[tokio::test]
#[ignore = "needs a local test database"]
async fn save_day_leaves_untouched_old_rows_alone() {
    // The CLI's Excel import could store a negative fare.
    let t = TestDb::new().await;
    t.db.ensure_schema().await.unwrap();
    let day = d("2026-12-24");
    run(
        &mut t.raw().await,
        "INSERT INTO trips VALUES (1, 'Bus', 'Old', 'x', -1.79, '2026-12-24', NOW())".into(),
    )
    .await;
    let old = entries(&t.day(day).await);
    let new = [added(ride("Early", "x", "1")), old[0].clone()];
    t.db.save_day(day, &old, &new).await.unwrap();
    assert_eq!(route(&t.day(day).await), ["Early", "Old"]);
    t.drop().await;
}

#[tokio::test]
#[ignore = "needs a local test database"]
async fn single_trip_update_and_delete() {
    let t = TestDb::new().await;
    t.db.ensure_schema().await.unwrap();
    let day = d("2026-12-24");
    t.db.save_day(day, &[], &[added(ride("A", "x", "1"))])
        .await
        .unwrap();
    let trip = t.day(day).await.remove(0);

    let moved = d("2027-01-01");
    t.db.update_trip(&trip, moved, &ride("Changed", "x", "0"))
        .await
        .unwrap();
    assert!(t.day(day).await.is_empty());
    let after = t.day(moved).await.remove(0);
    assert_eq!(
        (after.id, after.details.from.as_str()),
        (trip.id, "Changed")
    );

    // `trip` is now out of date.
    assert!(matches!(
        t.db.update_trip(&trip, day, &ride("B", "x", "1")).await,
        Err(Error::Conflict)
    ));
    assert!(matches!(
        t.db.delete_trip(&trip).await,
        Err(Error::Conflict)
    ));
    t.db.delete_trip(&after).await.unwrap();
    assert!(t.db.trips().await.unwrap().is_empty());
    t.drop().await;
}

#[tokio::test]
#[ignore = "needs a local test database"]
async fn periods_close_the_active_one_and_never_overlap() {
    let t = TestDb::new().await;
    t.db.ensure_schema().await.unwrap();
    run(
        &mut t.raw().await,
        "UPDATE concession_periods SET start_date = '2024-01-03'".into(),
    )
    .await;
    let label = Some(" Adult ".to_string());
    t.db.add_period(&period("2026-12-03", label.clone()))
        .await
        .unwrap();

    let periods = t.db.periods().await.unwrap();
    assert_eq!(periods[0].details.end, Some(d("2026-12-02")));
    assert_eq!(
        (periods[1].details.end, periods[1].details.label.as_deref()),
        (None, Some("Adult"))
    );

    // Refused changes leave both periods as they were.
    for start in ["2026-12-03", "2025-01-01"] {
        assert!(matches!(
            t.db.add_period(&period(start, None)).await,
            Err(Error::Invalid(_))
        ));
    }
    let mut stretched = periods[0].details.clone();
    stretched.end = Some(d("2026-12-03"));
    assert!(matches!(
        t.db.update_period(&periods[0], &stretched).await,
        Err(Error::Invalid(_))
    ));
    stretched.end = None;
    assert!(matches!(
        t.db.update_period(&periods[0], &stretched).await,
        Err(Error::Invalid(_))
    ));
    assert_eq!(t.db.periods().await.unwrap(), periods);

    let mut edited = periods[1].details.clone();
    edited.reset_day = 15;
    edited.label = None;
    t.db.update_period(&periods[1], &edited).await.unwrap();
    assert_eq!(t.db.periods().await.unwrap()[1].details, edited);
    // `periods` is now out of date.
    let stale = t.db.update_period(&periods[1], &edited).await;
    assert!(matches!(stale, Err(Error::Conflict)));
    t.drop().await;
}

#[tokio::test]
#[ignore = "needs a local test database"]
async fn the_background_thread_loads_and_saves() {
    let t = TestDb::new().await;
    let backend = Backend::spawn(Ok(t.config.clone()), || {});
    let wait = || {
        backend
            .replies
            .recv_timeout(std::time::Duration::from_secs(20))
            .unwrap()
    };

    backend.requests.send(Request::Load).unwrap();
    let Reply::Loaded(Ok(data)) = wait() else {
        panic!("could not load")
    };
    assert!(
        data.trips.is_empty(),
        "a new database gets its tables and loads empty"
    );

    let day = d("2026-12-25");
    let save = || Request::SaveDay {
        date: day,
        original: vec![],
        entries: vec![added(ride("Clementi", "Dover", "0.99"))],
    };
    backend.requests.send(save()).unwrap();
    let Reply::Saved {
        result: Ok(()),
        data: Ok(data),
    } = wait()
    else {
        panic!("could not save")
    };
    assert_eq!((data.day(day).len(), data.days.len()), (1, 1));
    assert_eq!(data.places.all.find("clementi"), Some("Clementi"));
    assert_eq!(data.recent_routes(5), [ride("Clementi", "Dover", "0.99")]);

    // The same save again is refused, and the reply carries the current trips.
    backend.requests.send(save()).unwrap();
    let Reply::Saved {
        result: Err(Error::Conflict),
        data: Ok(data),
    } = wait()
    else {
        panic!("a stale save must be refused")
    };
    assert_eq!(data.trips.len(), 1);
    t.drop().await;
}

#[tokio::test]
#[ignore = "needs a local test database"]
async fn several_days_save_together_or_not_at_all() {
    let t = TestDb::new().await;
    t.db.ensure_schema().await.unwrap();
    let (a, b) = (d("2026-12-24"), d("2026-12-28"));
    t.db.save_day(a, &[], &[added(ride("Old", "x", "1"))])
        .await
        .unwrap();
    let old = entries(&t.day(a).await);
    let copy = added(ride("Copy", "x", "2"));
    let changes = [
        DayChange {
            date: b,
            original: vec![],
            entries: vec![copy.clone()],
        },
        DayChange {
            date: a,
            original: old.clone(),
            entries: vec![old[0].clone(), copy.clone()],
        },
    ];
    t.db.save_days(&changes).await.unwrap();
    assert_eq!(route(&t.day(a).await), ["Old", "Copy"]);
    assert_eq!(route(&t.day(b).await), ["Copy"]);

    // Day c is fine on its own, but day a is out of date, so neither is written.
    let c = d("2026-12-30");
    let stale = [
        DayChange {
            date: c,
            original: vec![],
            entries: vec![copy],
        },
        changes[1].clone(),
    ];
    assert!(matches!(t.db.save_days(&stale).await, Err(Error::Conflict)));
    assert!(t.day(c).await.is_empty());
    assert_eq!(t.day(a).await.len(), 2);
    t.drop().await;
}
