//! EZ-Track core: rules and database access, with no UI code.

pub mod config;
pub mod cycles;
pub mod db;
pub mod error;
pub mod model;
pub mod summary;

pub use error::{Error, Result};
