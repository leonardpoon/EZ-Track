//! Everything that talks to the SQLite file. Each write is one transaction.
//!
//! Money is stored as whole cents, because SQLite has no exact decimal type.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use chrono::{DateTime, Days, Local, NaiveDate, Utc};
use rust_decimal::Decimal;
use rust_decimal::prelude::ToPrimitive;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePool, SqlitePoolOptions};
use sqlx::{QueryBuilder, Sqlite, SqliteConnection, Transaction};

use crate::cycles::{DEFAULT_RESET_DAY, NEW_PERIOD_THRESHOLD};
use crate::error::{Error, Result, invalid};
use crate::model::{DayChange, DayEntry, Mode, NewTrip, Period, PeriodDetails, Trip, TripDetails};

const CREATE_TRIPS: &str = "
CREATE TABLE IF NOT EXISTS trips (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  mode_of_transport TEXT NOT NULL CHECK (mode_of_transport IN ('Bus', 'Train')),
  starting_location TEXT NOT NULL,
  ending_location TEXT NOT NULL,
  fare_cents INTEGER NOT NULL,
  date TEXT NOT NULL,
  created_at TEXT DEFAULT CURRENT_TIMESTAMP
)";

const CREATE_PERIODS: &str = "
CREATE TABLE IF NOT EXISTS concession_periods (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  start_date TEXT NOT NULL,
  end_date TEXT NULL,
  cycle_reset_day INTEGER NOT NULL,
  threshold_cents INTEGER NOT NULL,
  label TEXT NULL,
  created_at TEXT DEFAULT CURRENT_TIMESTAMP
)";

const INSERT_TRIP: &str = "INSERT INTO trips \
  (mode_of_transport, starting_location, ending_location, fare_cents, date) \
  VALUES (?, ?, ?, ?, ?)";

const INSERT_PERIOD: &str = "INSERT INTO concession_periods \
  (start_date, end_date, cycle_reset_day, threshold_cents, label) VALUES (?, ?, ?, ?, ?)";

#[derive(Clone)]
pub struct Db {
    pool: SqlitePool,
}

/// `EZTRACK_DB`, or `trips.db` in the user's own app folder.
pub fn default_path() -> Result<PathBuf> {
    if let Some(path) = std::env::var_os("EZTRACK_DB") {
        return Ok(path.into());
    }
    crate::settings::folder()
        .map(|folder| folder.join("trips.db"))
        .ok_or_else(|| Error::Config("no folder to keep the trips in was found".into()))
}

/// Amounts are checked to have at most 2 decimal places before they are saved.
fn to_cents(amount: Decimal) -> i64 {
    let cents = (amount * Decimal::ONE_HUNDRED).round();
    cents.to_i64().expect("amounts are checked to be small")
}

fn from_cents(cents: i64) -> Decimal {
    Decimal::new(cents, 2)
}

#[derive(sqlx::FromRow)]
struct TripRow {
    id: i32,
    mode_of_transport: String,
    starting_location: String,
    ending_location: String,
    fare_cents: i64,
    date: NaiveDate,
    created_at: Option<DateTime<Utc>>,
}

impl TripRow {
    fn details(&self) -> Result<TripDetails> {
        let Some(mode) = Mode::parse(&self.mode_of_transport) else {
            return invalid(format!(
                "Unknown mode \"{}\" in the database.",
                self.mode_of_transport
            ));
        };
        Ok(TripDetails {
            mode,
            from: self.starting_location.clone(),
            to: self.ending_location.clone(),
            fare: from_cents(self.fare_cents),
        })
    }
}

#[derive(sqlx::FromRow)]
struct PeriodRow {
    id: i32,
    start_date: NaiveDate,
    end_date: Option<NaiveDate>,
    cycle_reset_day: i32,
    threshold_cents: i64,
    label: Option<String>,
}

impl PeriodRow {
    fn into_period(self) -> Result<Period> {
        let reset_day = u32::try_from(self.cycle_reset_day).unwrap_or(0);
        if !(1..=28).contains(&reset_day) {
            return invalid(format!("Period {} has an invalid reset day.", self.id));
        }
        Ok(Period {
            id: self.id,
            details: PeriodDetails {
                start: self.start_date,
                end: self.end_date,
                reset_day,
                threshold: from_cents(self.threshold_cents),
                label: self.label,
            },
        })
    }
}

impl Db {
    /// Opens the file, or creates an empty one.
    pub async fn open(path: &Path) -> Result<Db> {
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder).map_err(|e| {
                Error::Config(format!("{} could not be created: {e}", folder.display()))
            })?;
        }
        let options = SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true);
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(options)
            .await?;
        Ok(Db { pool })
    }

    /// Takes the write lock at once, so what a write checks cannot change
    /// before it is done, even with the app open twice.
    async fn write(&self) -> Result<Transaction<'static, Sqlite>> {
        Ok(self.pool.begin_with("BEGIN IMMEDIATE").await?)
    }

    pub async fn close(&self) {
        self.pool.close().await;
    }

    /// Creates missing tables, and the first period if there is none.
    pub async fn ensure_schema(&self) -> Result<()> {
        sqlx::query(CREATE_TRIPS).execute(&self.pool).await?;
        sqlx::query(CREATE_PERIODS).execute(&self.pool).await?;

        let mut tx = self.write().await?;
        if load_periods(&mut tx).await?.is_empty() {
            let first: Option<NaiveDate> = sqlx::query_scalar("SELECT MIN(date) FROM trips")
                .fetch_one(&mut *tx)
                .await?;
            let start = first.unwrap_or_else(|| Local::now().date_naive());
            let seed = PeriodDetails {
                start,
                end: None,
                reset_day: DEFAULT_RESET_DAY,
                threshold: NEW_PERIOD_THRESHOLD,
                label: Some("Monthly concession".into()),
            };
            insert_period(&mut tx, &seed).await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// Every trip in (date, id) order, numbered for display. No row limit.
    pub async fn trips(&self) -> Result<Vec<Trip>> {
        let rows: Vec<TripRow> = sqlx::query_as(
            "SELECT id, mode_of_transport, starting_location, ending_location, fare_cents, \
             date, created_at FROM trips ORDER BY date, id",
        )
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter()
            .enumerate()
            .map(|(i, row)| {
                Ok(Trip {
                    id: row.id,
                    number: i + 1,
                    date: row.date,
                    details: row.details()?,
                    created_at: row.created_at,
                })
            })
            .collect()
    }

    /// Every period, oldest first.
    pub async fn periods(&self) -> Result<Vec<Period>> {
        load_periods(&mut *self.pool.acquire().await?).await
    }

    /// Adds many trips at once (repeat a day, import). All or nothing.
    pub async fn insert_trips(&self, trips: &[NewTrip]) -> Result<usize> {
        let trips = trips
            .iter()
            .map(|t| {
                Ok(NewTrip {
                    date: t.date,
                    details: t.details.validated()?,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let mut tx = self.write().await?;
        for chunk in trips.chunks(500) {
            QueryBuilder::new(
                "INSERT INTO trips (mode_of_transport, starting_location, ending_location, \
                 fare_cents, date) ",
            )
            .push_values(chunk, |mut row, trip| {
                row.push_bind(trip.details.mode.as_str())
                    .push_bind(&trip.details.from)
                    .push_bind(&trip.details.to)
                    .push_bind(to_cents(trip.details.fare))
                    .push_bind(trip.date);
            })
            .build()
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(trips.len())
    }

    /// Saves a whole day: adds, changes, deletions and reordering together.
    ///
    /// `original` is the day as it was loaded and `entries` is the day as it
    /// should become, in order. If the stored day no longer matches `original`
    /// nothing is written and the result is `Error::Conflict`.
    ///
    /// Order within a day is by id, so the entries are written onto the day's
    /// ids in ascending order. A new row always gets the highest id, so without
    /// this a trip added in the middle would show up last.
    pub async fn save_day(
        &self,
        date: NaiveDate,
        original: &[DayEntry],
        entries: &[DayEntry],
    ) -> Result<()> {
        let mut tx = self.write().await?;
        write_day(&mut tx, date, original, entries).await?;
        tx.commit().await?;
        Ok(())
    }

    /// Saves several days like `save_day`, all or nothing.
    pub async fn save_days(&self, days: &[DayChange]) -> Result<()> {
        let mut tx = self.write().await?;
        for day in days {
            write_day(&mut tx, day.date, &day.original, &day.entries).await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// Changes one trip, which may move it to another date.
    pub async fn update_trip(
        &self,
        original: &Trip,
        date: NaiveDate,
        details: &TripDetails,
    ) -> Result<()> {
        let details = details.validated()?;
        let mut tx = self.write().await?;
        lock_unchanged(&mut tx, original).await?;
        update_trip_row(&mut tx, original.id, date, &details).await?;
        tx.commit().await?;
        Ok(())
    }

    pub async fn delete_trip(&self, original: &Trip) -> Result<()> {
        let mut tx = self.write().await?;
        lock_unchanged(&mut tx, original).await?;
        sqlx::query("DELETE FROM trips WHERE id = ?")
            .bind(original.id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Adds an active period and closes the current one on the day before.
    /// `new.end` is ignored: a new period is always the active one.
    pub async fn add_period(&self, new: &PeriodDetails) -> Result<()> {
        let new = PeriodDetails {
            end: None,
            ..new.clone()
        }
        .validated()?;
        let start = new.start;
        let mut tx = self.write().await?;
        let mut others = load_periods(&mut tx).await?;
        if let Some(open) = others.iter_mut().find(|p| p.details.end.is_none()) {
            if start <= open.details.start {
                return invalid("The new period must start after the active period's start date.");
            }
            let close = start - Days::new(1);
            open.details.end = Some(close);
            sqlx::query("UPDATE concession_periods SET end_date = ? WHERE id = ?")
                .bind(close)
                .bind(open.id)
                .execute(&mut *tx)
                .await?;
        }
        check_overlap(&new, others.iter())?;
        insert_period(&mut tx, &new).await?;
        tx.commit().await?;
        Ok(())
    }

    pub async fn update_period(&self, original: &Period, details: &PeriodDetails) -> Result<()> {
        let id = original.id;
        let details = details.validated()?;
        let mut tx = self.write().await?;
        let periods = load_periods(&mut tx).await?;
        if !periods.contains(original) {
            return Err(Error::Conflict);
        }
        check_overlap(&details, periods.iter().filter(|p| p.id != id))?;
        sqlx::query(
            "UPDATE concession_periods SET start_date = ?, end_date = ?, cycle_reset_day = ?, \
             threshold_cents = ?, label = ? WHERE id = ?",
        )
        .bind(details.start)
        .bind(details.end)
        .bind(details.reset_day as i32)
        .bind(to_cents(details.threshold))
        .bind(&details.label)
        .bind(id)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(())
    }
}

async fn load_periods(conn: &mut SqliteConnection) -> Result<Vec<Period>> {
    let rows: Vec<PeriodRow> = sqlx::query_as(
        "SELECT id, start_date, end_date, cycle_reset_day, threshold_cents, label \
         FROM concession_periods ORDER BY start_date, id",
    )
    .fetch_all(conn)
    .await?;
    rows.into_iter().map(PeriodRow::into_period).collect()
}

async fn insert_period(conn: &mut SqliteConnection, period: &PeriodDetails) -> Result<()> {
    sqlx::query(INSERT_PERIOD)
        .bind(period.start)
        .bind(period.end)
        .bind(period.reset_day as i32)
        .bind(to_cents(period.threshold))
        .bind(&period.label)
        .execute(conn)
        .await?;
    Ok(())
}

fn check_overlap<'a>(new: &PeriodDetails, others: impl Iterator<Item = &'a Period>) -> Result<()> {
    for other in others {
        if new.overlaps(&other.details) {
            let end = other
                .details
                .end
                .map_or("active".into(), |e| e.format("%d-%m-%Y").to_string());
            return invalid(format!(
                "This overlaps the period from {} to {end}.",
                other.details.start.format("%d-%m-%Y")
            ));
        }
    }
    Ok(())
}

/// Checks a trip still has the values the user was shown.
async fn lock_unchanged(conn: &mut SqliteConnection, original: &Trip) -> Result<()> {
    let row: Option<TripRow> = sqlx::query_as(
        "SELECT id, mode_of_transport, starting_location, ending_location, fare_cents, \
         date, created_at FROM trips WHERE id = ?",
    )
    .bind(original.id)
    .fetch_optional(conn)
    .await?;
    match row {
        Some(row) if row.date == original.date && row.details()? == original.details => Ok(()),
        _ => Err(Error::Conflict),
    }
}

async fn update_trip_row(
    conn: &mut SqliteConnection,
    id: i32,
    date: NaiveDate,
    details: &TripDetails,
) -> Result<()> {
    sqlx::query(
        "UPDATE trips SET mode_of_transport = ?, starting_location = ?, ending_location = ?, \
         fare_cents = ?, date = ? WHERE id = ?",
    )
    .bind(details.mode.as_str())
    .bind(&details.from)
    .bind(&details.to)
    .bind(to_cents(details.fare))
    .bind(date)
    .bind(id)
    .execute(conn)
    .await?;
    Ok(())
}

async fn write_day(
    conn: &mut SqliteConnection,
    date: NaiveDate,
    original: &[DayEntry],
    entries: &[DayEntry],
) -> Result<()> {
    let before: HashMap<i32, &TripDetails> = original
        .iter()
        .filter_map(|e| Some((e.id?, &e.details)))
        .collect();
    let mut kept = HashSet::new();
    let mut wanted = Vec::with_capacity(entries.len());
    for entry in entries {
        let unchanged = match entry.id {
            Some(id) => {
                let Some(old) = before.get(&id) else {
                    return invalid("A trip in the list does not belong to this day.");
                };
                if !kept.insert(id) {
                    return invalid("The same trip is in the list twice.");
                }
                **old == entry.details
            }
            None => false,
        };
        // Old rows that nobody touched may break newer rules; leave them be.
        wanted.push(if unchanged {
            entry.details.clone()
        } else {
            entry.details.validated()?
        });
    }

    let rows: Vec<TripRow> = sqlx::query_as(
        "SELECT id, mode_of_transport, starting_location, ending_location, fare_cents, \
         date, created_at FROM trips WHERE date = ? ORDER BY id",
    )
    .bind(date)
    .fetch_all(&mut *conn)
    .await?;
    let mut stored = HashMap::new();
    for row in &rows {
        stored.insert(row.id, row.details()?);
    }
    if stored.len() != before.len() || before.iter().any(|(id, d)| stored.get(id) != Some(d)) {
        return Err(Error::Conflict);
    }

    for id in before.keys().filter(|id| !kept.contains(id)) {
        sqlx::query("DELETE FROM trips WHERE id = ?")
            .bind(id)
            .execute(&mut *conn)
            .await?;
        stored.remove(id);
    }
    for (entry, details) in entries.iter().zip(&wanted) {
        if entry.id.is_none() {
            let done = sqlx::query(INSERT_TRIP)
                .bind(details.mode.as_str())
                .bind(&details.from)
                .bind(&details.to)
                .bind(to_cents(details.fare))
                .bind(date)
                .execute(&mut *conn)
                .await?;
            let id = i32::try_from(done.last_insert_rowid())
                .map_err(|_| Error::Invalid("The database has run out of trip ids.".into()))?;
            stored.insert(id, details.clone());
        }
    }
    let mut slots: Vec<i32> = stored.keys().copied().collect();
    slots.sort_unstable();
    for (id, details) in slots.iter().zip(&wanted) {
        if stored[id] != *details {
            update_trip_row(conn, *id, date, details).await?;
        }
    }
    Ok(())
}
