use thiserror::Error;

#[derive(Debug, Error)]
pub enum Error {
    #[error("paper {0} has no PDF link")]
    PdfLinkNotFound(String),

    #[error("invalid PDF link URL: {0}")]
    InvalidUrl(String),

    #[error("PDF download failed: {0}")]
    Download(String),

    #[error("PDF parsing failed: {0}")]
    Parse(String),

    #[error("PDF contains no extractable text")]
    NoText,
}

pub type Result<T> = std::result::Result<T, Error>;
