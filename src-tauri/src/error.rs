use serde::ser::Serializer;
use serde::Serialize;

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("database error: {0}")]
    Database(#[from] rusqlite::Error),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("database initialization failed: {0}")]
    Initialization(String),
    #[error("application data directory is unavailable: {0}")]
    AppDataDir(String),
    #[error("background task failed: {0}")]
    Task(String),
    #[error("database connection lock was poisoned")]
    LockPoisoned,
}

impl Serialize for AppError {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&self.to_string())
    }
}
