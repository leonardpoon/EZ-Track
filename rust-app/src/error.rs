#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The input breaks a rule. The text is ready to show to the user.
    #[error("{0}")]
    Invalid(String),
    /// Someone (another PC, the old CLI) changed the data since it was loaded.
    #[error("These trips were changed somewhere else. Reload and try again.")]
    Conflict,
    #[error("Settings problem: {0}")]
    Config(String),
    #[error("Database error: {0}")]
    Db(#[from] sqlx::Error),
}

pub type Result<T> = std::result::Result<T, Error>;

pub(crate) fn invalid<T>(message: impl Into<String>) -> Result<T> {
    Err(Error::Invalid(message.into()))
}
