use thiserror::Error;

#[derive(Debug, Error)]
pub enum JobError {
    #[error("SQLite job store: {0}")]
    Sqlite(#[from] rusqlite::Error),

    #[error("artifact storage: {0}")]
    Io(#[from] std::io::Error),

    #[error("job serialization: {0}")]
    Serialization(#[from] serde_json::Error),

    #[error("job {0} was not found")]
    NotFound(i64),

    #[error("job {job_id} has no artifact named {name:?}")]
    ArtifactNotFound { job_id: i64, name: String },

    #[error("job {0} is not active")]
    NotActive(i64),

    #[error("invalid job request: {0}")]
    InvalidRequest(String),

    #[error("invalid persisted job data: {0}")]
    InvalidData(String),

    #[error("job store mutex was poisoned")]
    StorePoisoned,

    #[error("job worker failed: {0}")]
    Worker(String),

    #[error("{0}")]
    Pipeline(String),

    #[error("system clock error: {0}")]
    Clock(String),
}

pub type Result<T> = std::result::Result<T, JobError>;
