use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobStatus {
    Queued,
    Running,
    Completed,
    Partial,
    Failed,
    Cancelled,
}

impl JobStatus {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Completed => "completed",
            Self::Partial => "partial",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }

    pub(crate) fn from_str(value: &str) -> Option<Self> {
        match value {
            "queued" => Some(Self::Queued),
            "running" => Some(Self::Running),
            "completed" => Some(Self::Completed),
            "partial" => Some(Self::Partial),
            "failed" => Some(Self::Failed),
            "cancelled" => Some(Self::Cancelled),
            _ => None,
        }
    }

    pub(crate) fn is_terminal(self) -> bool {
        matches!(
            self,
            Self::Completed | Self::Partial | Self::Failed | Self::Cancelled
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobStage {
    Planning,
    Searching,
    /// Picks the most relevant candidates before any PDF is downloaded.
    Screening,
    Downloading,
    Parsing,
    Reviewing,
    Verifying,
    Reporting,
}

impl JobStage {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Planning => "planning",
            Self::Searching => "searching",
            Self::Screening => "screening",
            Self::Downloading => "downloading",
            Self::Parsing => "parsing",
            Self::Reviewing => "reviewing",
            Self::Verifying => "verifying",
            Self::Reporting => "reporting",
        }
    }

    pub(crate) fn from_str(value: &str) -> Option<Self> {
        match value {
            "planning" => Some(Self::Planning),
            "searching" => Some(Self::Searching),
            "screening" => Some(Self::Screening),
            "downloading" => Some(Self::Downloading),
            "parsing" => Some(Self::Parsing),
            "reviewing" => Some(Self::Reviewing),
            "verifying" => Some(Self::Verifying),
            "reporting" => Some(Self::Reporting),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobEventKind {
    Queued,
    Started,
    Progress,
    Warning,
    CancellationRequested,
    Completed,
    Partial,
    Failed,
    Cancelled,
}

impl JobEventKind {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Started => "started",
            Self::Progress => "progress",
            Self::Warning => "warning",
            Self::CancellationRequested => "cancellation_requested",
            Self::Completed => "completed",
            Self::Partial => "partial",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }

    pub(crate) fn from_str(value: &str) -> Option<Self> {
        match value {
            "queued" => Some(Self::Queued),
            "started" => Some(Self::Started),
            "progress" => Some(Self::Progress),
            "warning" => Some(Self::Warning),
            "cancellation_requested" => Some(Self::CancellationRequested),
            "completed" => Some(Self::Completed),
            "partial" => Some(Self::Partial),
            "failed" => Some(Self::Failed),
            "cancelled" => Some(Self::Cancelled),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobEvent {
    pub sequence: i64,
    pub kind: JobEventKind,
    pub stage: Option<JobStage>,
    pub message: String,
    pub completed: Option<i64>,
    pub total: Option<i64>,
    pub timestamp_millis: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobFailure {
    pub stage: Option<JobStage>,
    pub source: Option<String>,
    pub message: String,
    pub timestamp_millis: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobArtifact {
    pub name: String,
    pub relative_path: String,
    pub content_type: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobRecord {
    pub id: i64,
    pub prompt: String,
    pub status: JobStatus,
    pub created_at_millis: i64,
    pub updated_at_millis: i64,
    pub error: Option<String>,
    pub events: Vec<JobEvent>,
    pub failures: Vec<JobFailure>,
    pub artifacts: Vec<JobArtifact>,
}
