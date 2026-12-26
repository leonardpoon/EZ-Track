//! The loaded data, and a background thread that does all database work so
//! the window never freezes.

use std::path::PathBuf;
use std::sync::mpsc;
use std::thread;

use chrono::NaiveDate;
use rust_decimal::Decimal;
use tokio::sync::mpsc as tokio_mpsc;

use crate::cycles::CycleCalendar;
use crate::db::Db;
use crate::error::{Error, Result};
use crate::model::{DayChange, DayEntry, NewTrip, Period, PeriodDetails, Trip, TripDetails};
use crate::places::PlaceBook;
use crate::summary::{CycleSummary, history};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DayTotal {
    pub date: NaiveDate,
    pub trips: usize,
    pub spent: Decimal,
}

/// Everything the screens show, rebuilt after each change.
pub struct Data {
    /// In (date, id) order.
    pub trips: Vec<Trip>,
    /// Oldest first.
    pub periods: Vec<Period>,
    pub calendar: CycleCalendar,
    pub places: PlaceBook,
    /// Days that have trips, newest first.
    pub days: Vec<DayTotal>,
    /// Cycles that have trips, oldest first.
    pub history: Vec<CycleSummary>,
}

impl Data {
    pub fn new(trips: Vec<Trip>, periods: Vec<Period>) -> Data {
        let mut days: Vec<DayTotal> = Vec::new();
        for trip in trips.iter().rev() {
            if days.last().is_none_or(|d| d.date != trip.date) {
                days.push(DayTotal {
                    date: trip.date,
                    trips: 0,
                    spent: Decimal::ZERO,
                });
            }
            let day = days.last_mut().unwrap();
            day.trips += 1;
            day.spent += trip.details.fare;
        }
        let calendar = CycleCalendar::new(&periods);
        Data {
            history: history(&trips, &calendar),
            periods,
            calendar,
            places: PlaceBook::new(&trips),
            days,
            trips,
        }
    }

    pub fn day(&self, date: NaiveDate) -> &[Trip] {
        self.between(date, date)
    }

    /// Trips from one date to another, both included.
    pub fn between(&self, from: NaiveDate, to: NaiveDate) -> &[Trip] {
        let start = self.trips.partition_point(|t| t.date < from);
        let end = self.trips.partition_point(|t| t.date <= to);
        &self.trips[start..end]
    }

    pub fn day_entries(&self, date: NaiveDate) -> Vec<DayEntry> {
        let entry = |t: &Trip| DayEntry {
            id: Some(t.id),
            details: t.details.clone(),
        };
        self.day(date).iter().map(entry).collect()
    }

    /// The most recently logged routes, without repeats.
    pub fn recent_routes(&self, limit: usize) -> Vec<TripDetails> {
        let mut newest: Vec<&Trip> = self.trips.iter().collect();
        newest.sort_by_key(|t| std::cmp::Reverse((t.created_at, t.id)));
        let mut routes: Vec<TripDetails> = Vec::new();
        for trip in newest {
            if routes.len() == limit {
                break;
            }
            let route = self.places.tidy(&trip.details);
            if !routes.contains(&route) {
                routes.push(route);
            }
        }
        routes
    }
}

pub enum Request {
    Load,
    SaveDay {
        date: NaiveDate,
        original: Vec<DayEntry>,
        entries: Vec<DayEntry>,
    },
    /// Several days at once, all or nothing.
    SaveDays(Vec<DayChange>),
    UpdateTrip {
        original: Trip,
        date: NaiveDate,
        details: TripDetails,
    },
    DeleteTrip {
        original: Trip,
    },
    InsertTrips(Vec<NewTrip>),
    AddPeriod(PeriodDetails),
    UpdatePeriod {
        original: Period,
        details: PeriodDetails,
    },
}

pub enum Reply {
    Loaded(Result<Data>),
    /// `data` is the state after the save, whether or not the save worked.
    Saved {
        result: Result<()>,
        data: Result<Data>,
    },
}

/// The window's end of the background thread.
pub struct Backend {
    pub requests: tokio_mpsc::UnboundedSender<Request>,
    pub replies: mpsc::Receiver<Reply>,
}

impl Backend {
    /// `path` is the database file; it is created if missing. `wake` runs after each reply, so the window knows to redraw.
    pub fn spawn(path: Result<PathBuf>, wake: impl Fn() + Send + 'static) -> Backend {
        let (requests, mut inbox) = tokio_mpsc::unbounded_channel();
        let (outbox, replies) = mpsc::channel();
        thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("could not start the database thread");
            runtime.block_on(async {
                let mut worker = Worker { path, db: None };
                while let Some(request) = inbox.recv().await {
                    let reply = worker.handle(request).await;
                    if outbox.send(reply).is_err() {
                        break;
                    }
                    wake();
                }
            });
        });
        Backend { requests, replies }
    }
}

struct Worker {
    path: Result<PathBuf>,
    db: Option<Db>,
}

impl Worker {
    async fn handle(&mut self, request: Request) -> Reply {
        if matches!(request, Request::Load) {
            return Reply::Loaded(self.load().await);
        }
        let result = self.write(request).await;
        Reply::Saved {
            result,
            data: self.load().await,
        }
    }

    async fn write(&mut self, request: Request) -> Result<()> {
        let db = self.db().await?;
        match request {
            Request::Load => Ok(()),
            Request::SaveDay {
                date,
                original,
                entries,
            } => db.save_day(date, &original, &entries).await,
            Request::SaveDays(days) => db.save_days(&days).await,
            Request::UpdateTrip {
                original,
                date,
                details,
            } => db.update_trip(&original, date, &details).await,
            Request::DeleteTrip { original } => db.delete_trip(&original).await,
            Request::InsertTrips(trips) => db.insert_trips(&trips).await.map(|_| ()),
            Request::AddPeriod(details) => db.add_period(&details).await,
            Request::UpdatePeriod { original, details } => {
                db.update_period(&original, &details).await
            }
        }
    }

    async fn db(&mut self) -> Result<Db> {
        if self.db.is_none() {
            let path = match &self.path {
                Ok(path) => path,
                Err(error) => return Err(Error::Config(error.to_string())),
            };
            let db = Db::open(path).await?;
            db.ensure_schema().await?;
            self.db = Some(db);
        }
        Ok(self.db.clone().unwrap())
    }

    async fn load(&mut self) -> Result<Data> {
        let db = self.db().await?;
        Ok(Data::new(db.trips().await?, db.periods().await?))
    }
}
