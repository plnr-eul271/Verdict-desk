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
    #[error("LLM error: {0}")]
    Llm(String),
    #[error("settings error: {0}")]
    Settings(String),
    #[error("parser error: {0}")]
    Parser(String),
    #[error("OCR error: {0}")]
    Ocr(String),
    #[error("PII shield error: {0}")]
    Pii(String),
    #[error("crypto error: {0}")]
    Crypto(String),
    #[error("EXIF error: {0}")]
    Exif(String),
    #[error("indexing error: {0}")]
    Indexing(String),
    #[error("database connection lock was poisoned")]
    LockPoisoned,
}

impl From<crate::llm::LlmError> for AppError {
    fn from(error: crate::llm::LlmError) -> Self {
        AppError::Llm(error.to_string())
    }
}

impl Serialize for AppError {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&self.to_string())
    }
}
