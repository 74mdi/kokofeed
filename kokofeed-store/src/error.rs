use thiserror::Error;

#[derive(Debug, Error)]
pub enum StoreError {
    #[error("the local database failed: {0}")]
    Database(#[from] rusqlite::Error),
    #[error("a stored record could not be read, it may come from a newer version: {0}")]
    Corrupt(#[from] serde_json::Error),
    #[error("the local database is from a newer version of the app (schema {found}, this app knows {supported})")]
    NewerSchema { found: i64, supported: i64 },
}

pub type Result<T> = std::result::Result<T, StoreError>;
