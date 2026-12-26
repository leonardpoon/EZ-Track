//! Database settings, read from `.env` with the same names the CLI uses.

use std::collections::HashMap;
use std::path::PathBuf;
use std::{env, fmt};

use crate::error::{Error, Result};

#[derive(Clone, PartialEq, Eq)]
pub struct DbConfig {
    pub host: String,
    pub port: u16,
    pub user: String,
    pub password: String,
    pub database: String,
    /// Require TLS and check the server's certificate and name.
    pub ssl: bool,
    pub ssl_ca: Option<PathBuf>,
}

// Written by hand so the password can never reach a log or error message.
impl fmt::Debug for DbConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "DbConfig({}:{}/{}, ssl: {})",
            self.host, self.port, self.database, self.ssl
        )
    }
}

const KEYS: [&str; 7] = [
    "DB_HOST",
    "DB_PORT",
    "DB_USER",
    "DB_PASSWORD",
    "DB_NAME",
    "DB_SSL",
    "DB_SSL_CA",
];

/// The `.env` built into a release made with `EZTRACK_BUNDLE_ENV`; otherwise empty.
const BUNDLED: &str = include_str!(concat!(env!("OUT_DIR"), "/bundled.env"));

impl DbConfig {
    /// Uses the built-in login if there is one. Otherwise uses the first `.env`
    /// found in the current folder, its parent, the program's folder or its
    /// parent. Real environment variables win over both.
    pub fn load() -> Result<DbConfig> {
        let mut folders = Vec::new();
        if let Ok(cwd) = env::current_dir() {
            folders.extend(cwd.parent().map(PathBuf::from));
            folders.insert(0, cwd);
        }
        if let Ok(exe) = env::current_exe() {
            // The program's own folder, then the one above it (dist's parent).
            folders.extend(exe.ancestors().skip(1).take(2).map(PathBuf::from));
        }
        let mut values = HashMap::new();
        if !BUNDLED.is_empty() {
            let bad = |_| Error::Config("the built-in login is not valid".into());
            for item in dotenvy::from_read_iter(BUNDLED.as_bytes()) {
                let (key, value) = item.map_err(bad)?;
                values.insert(key, value);
            }
        } else if let Some(path) = folders.iter().map(|f| f.join(".env")).find(|p| p.is_file()) {
            let bad = |_| Error::Config(format!("{} is not a valid .env file", path.display()));
            for item in dotenvy::from_path_iter(&path).map_err(bad)? {
                let (key, value) = item.map_err(bad)?;
                values.insert(key, value);
            }
        }
        for key in KEYS {
            if let Ok(value) = env::var(key) {
                values.insert(key.into(), value);
            }
        }
        DbConfig::from_values(&values)
    }

    fn from_values(values: &HashMap<String, String>) -> Result<DbConfig> {
        let get = |key: &str| values.get(key).map(|v| v.trim()).filter(|v| !v.is_empty());
        let required = |key: &str| {
            get(key)
                .map(String::from)
                .ok_or_else(|| Error::Config(format!("{key} is not set")))
        };
        Ok(DbConfig {
            host: required("DB_HOST")?,
            port: match get("DB_PORT") {
                Some(port) => port
                    .parse()
                    .map_err(|_| Error::Config("DB_PORT is not a valid port number".into()))?,
                None => 3306,
            },
            user: required("DB_USER")?,
            password: values.get("DB_PASSWORD").cloned().unwrap_or_default(),
            database: get("DB_NAME").unwrap_or("transit_tracker").into(),
            ssl: get("DB_SSL").is_some_and(|v| v.eq_ignore_ascii_case("true")),
            ssl_ca: get("DB_SSL_CA").map(PathBuf::from),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(pairs: &[(&str, &str)]) -> Result<DbConfig> {
        DbConfig::from_values(
            &pairs
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
        )
    }

    #[test]
    fn defaults_and_errors() {
        let config = parse(&[
            ("DB_HOST", "h"),
            ("DB_USER", "u"),
            ("DB_PASSWORD", "secret"),
        ])
        .unwrap();
        assert_eq!(
            (config.port, config.database.as_str(), config.ssl),
            (3306, "transit_tracker", false)
        );
        assert!(!format!("{config:?}").contains("secret"));

        let config = parse(&[
            ("DB_HOST", "h"),
            ("DB_USER", "u"),
            ("DB_SSL", "True"),
            ("DB_PORT", "4000"),
        ]);
        assert_eq!(config.map(|c| (c.ssl, c.port)).unwrap(), (true, 4000));

        assert!(parse(&[("DB_USER", "u")]).is_err());
        assert!(parse(&[("DB_HOST", "h"), ("DB_USER", "u"), ("DB_PORT", "x")]).is_err());
    }
}
