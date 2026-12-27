mod artifacts;
mod config;
mod error;
mod models;
mod service;
mod store;

pub use artifacts::FilesystemArtifactStore;
pub use config::{DEFAULT_MAX_REVIEWED_PAPERS, PipelineConfig};
pub use error::{JobError, Result};
pub use models::{JobArtifact, JobEvent, JobEventKind, JobFailure, JobRecord, JobStage, JobStatus};
pub use service::ResearchJobService;
pub use store::SqliteJobStore;

#[cfg(test)]
mod tests;
