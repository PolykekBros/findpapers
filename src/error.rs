use thiserror::Error;

#[derive(Debug, Error)]
pub enum Error {
    #[error("network: {0}")]
    Network(#[from] reqwest::Error),

    #[error("parse: {0}")]
    Parse(String),

    #[error("api: {0}")]
    Api(String),
}

pub type Result<T> = std::result::Result<T, Error>;
