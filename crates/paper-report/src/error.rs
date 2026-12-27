use std::io;

#[derive(Debug, thiserror::Error)]
pub enum ReportError {
    #[error("PDF compiler is disabled")]
    Disabled,

    #[error("could not write the intermediate HTML for compilation: {0}")]
    Io(#[from] io::Error),

    #[error("PDF compiler `{program}` failed: {message}")]
    Compiler { program: String, message: String },

    #[error("PDF compiler `{program}` timed out after {seconds}s")]
    Timeout { program: String, seconds: u64 },

    #[error("PDF compiler produced an empty document")]
    EmptyOutput,
}

pub type Result<T> = std::result::Result<T, ReportError>;
