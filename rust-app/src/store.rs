//! The loaded data, and a background thread that does all database work so
//! the window never freezes.

use std::sync::mpsc;
use std::thread;

use chrono::NaiveDate;
use rust_decimal::Decimal;
use tokio::sync::mpsc as tokio_mpsc;

use crate::config::DbConfig;
use crate::cycles::CycleCalendar;
use crate::db::Db;
use crate::error::{Error, Result};
use crate::model::{DayEntry, Trip, TripDetails};
use crate::places::Places;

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
    pub calendar: CycleCalendar,
    pub places: Places,
    /// Days that have trips, newest first.
    pub days: Vec<DayTotal>,
}

impl Data {
    pub fn new(trips: Vec<Trip>, periods: &[crate::model::Period]) -> Data {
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
        Data {
            calendar: CycleCalendar::new(periods),
            places: Places::new(&trips),
            days,
            trips,
        }
    }

    pub fn day(&self, date: NaiveDate) -> &[Trip] {
        let start = self.trips.partition_point(|t| t.date < date);
        let end = self.trips.partition_point(|t| t.date <= date);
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
            if !routes.contains(&trip.details) {
                routes.push(trip.details.clone());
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
    /// `wake` runs after each reply, so the window knows to redraw.
    pub fn spawn(config: Result<DbConfig>, wake: impl Fn() + Send + 'static) -> Backend {
        let (requests, mut inbox) = tokio_mpsc::unbounded_channel();
        let (outbox, replies) = mpsc::channel();
        thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("could not start the database thread");
            runtime.block_on(async {
                let mut worker = Worker { config, db: None };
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
    config: Result<DbConfig>,
    db: Option<Db>,
}

impl Worker {
    async fn handle(&mut self, request: Request) -> Reply {
        match request {
            Request::Load => Reply::Loaded(self.load().await),
            Request::SaveDay {
                date,
                original,
                entries,
            } => {
                let result = match self.db().await {
                    Ok(db) => db.save_day(date, &original, &entries).await,
                    Err(error) => Err(error),
                };
                Reply::Saved {
                    result,
                    data: self.load().await,
                }
            }
        }
    }

    async fn db(&mut self) -> Result<Db> {
        if self.db.is_none() {
            let config = match &self.config {
                Ok(config) => config,
                Err(error) => return Err(Error::Config(error.to_string())),
            };
            let db = Db::connect(config).await?;
            db.ensure_schema().await?;
            self.db = Some(db);
        }
        Ok(self.db.clone().unwrap())
    }

    async fn load(&mut self) -> Result<Data> {
        let db = self.db().await?;
        Ok(Data::new(db.trips().await?, &db.periods().await?))
    }
}
