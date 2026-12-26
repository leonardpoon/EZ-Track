//! EZ-Track: rules and database access, and the window on top (`ui`).

pub mod config;
pub mod cycles;
pub mod db;
pub mod error;
pub mod files;
pub mod insights;
pub mod model;
pub mod names;
pub mod places;
pub mod settings;
pub mod store;
pub mod summary;
pub mod ui;

pub use error::{Error, Result};
