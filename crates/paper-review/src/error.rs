use thiserror::Error;

#[derive(Debug, Error)]
pub enum ReviewError {
    #[error("agent backend: {0}")]
    Backend(String),

    #[error("invalid review input: {0}")]
    InvalidInput(String),

    #[error("invalid structured agent output: {0}")]
    InvalidOutput(String),
}

pub type Result<T> = std::result::Result<T, ReviewError>;
