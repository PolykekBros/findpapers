use crate::{
    JobArtifact, JobError, JobEvent, JobEventKind, JobFailure, JobRecord, JobStage, JobStatus,
    Result,
};
use rusqlite::{Connection, OptionalExtension, params};
use std::{
    path::Path,
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};

pub struct SqliteJobStore {
    connection: Mutex<Connection>,
}

impl SqliteJobStore {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let connection = Connection::open(path)?;
        Self::from_connection(connection)
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::from_connection(Connection::open_in_memory()?)
    }

    fn from_connection(connection: Connection) -> Result<Self> {
        connection.execute_batch(
            "PRAGMA foreign_keys = ON;
             CREATE TABLE IF NOT EXISTS jobs (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 prompt TEXT NOT NULL,
                 status TEXT NOT NULL,
                 created_at_millis INTEGER NOT NULL,
                 updated_at_millis INTEGER NOT NULL,
                 error TEXT
             );
             CREATE TABLE IF NOT EXISTS job_events (
                 sequence INTEGER PRIMARY KEY AUTOINCREMENT,
                 job_id INTEGER NOT NULL REFERENCES jobs(id) ON DELETE CASCADE,
                 kind TEXT NOT NULL,
                 stage TEXT,
                 message TEXT NOT NULL,
                 completed INTEGER,
                 total INTEGER,
                 timestamp_millis INTEGER NOT NULL
             );
             CREATE INDEX IF NOT EXISTS job_events_by_job
                 ON job_events(job_id, sequence);
             CREATE TABLE IF NOT EXISTS job_failures (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 job_id INTEGER NOT NULL REFERENCES jobs(id) ON DELETE CASCADE,
                 stage TEXT,
                 source TEXT,
                 message TEXT NOT NULL,
                 timestamp_millis INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS job_artifacts (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 job_id INTEGER NOT NULL REFERENCES jobs(id) ON DELETE CASCADE,
                 name TEXT NOT NULL,
                 relative_path TEXT NOT NULL,
                 content_type TEXT NOT NULL,
                 UNIQUE(job_id, name)
             );",
        )?;
        Ok(Self {
            connection: Mutex::new(connection),
        })
    }

    pub fn create_job(&self, prompt: &str) -> Result<i64> {
        let now = timestamp_millis()?;
        let mut connection = self
            .connection
            .lock()
            .map_err(|_| JobError::StorePoisoned)?;
        let transaction = connection.transaction()?;
        transaction.execute(
            "INSERT INTO jobs (prompt, status, created_at_millis, updated_at_millis)
             VALUES (?1, ?2, ?3, ?3)",
            params![prompt, JobStatus::Queued.as_str(), now],
        )?;
        let id = transaction.last_insert_rowid();
        transaction.execute(
            "INSERT INTO job_events
                (job_id, kind, message, timestamp_millis)
             VALUES (?1, ?2, ?3, ?4)",
            params![id, JobEventKind::Queued.as_str(), "Job queued", now],
        )?;
        transaction.commit()?;
        Ok(id)
    }

    pub fn set_status(&self, id: i64, status: JobStatus, error: Option<&str>) -> Result<()> {
        let now = timestamp_millis()?;
        let connection = self
            .connection
            .lock()
            .map_err(|_| JobError::StorePoisoned)?;
        let changed = connection.execute(
            "UPDATE jobs
             SET status = ?1, updated_at_millis = ?2, error = ?3
             WHERE id = ?4",
            params![status.as_str(), now, error, id],
        )?;
        if changed == 0 {
            return Err(JobError::NotFound(id));
        }
        Ok(())
    }

    pub fn append_event(
        &self,
        job_id: i64,
        kind: JobEventKind,
        stage: Option<JobStage>,
        message: &str,
        completed: Option<i64>,
        total: Option<i64>,
    ) -> Result<i64> {
        let now = timestamp_millis()?;
        let connection = self
            .connection
            .lock()
            .map_err(|_| JobError::StorePoisoned)?;
        connection.execute(
            "INSERT INTO job_events
                (job_id, kind, stage, message, completed, total, timestamp_millis)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                job_id,
                kind.as_str(),
                stage.map(JobStage::as_str),
                message,
                completed,
                total,
                now
            ],
        )?;
        Ok(connection.last_insert_rowid())
    }

    pub fn append_failure(
        &self,
        job_id: i64,
        stage: Option<JobStage>,
        source: Option<&str>,
        message: &str,
    ) -> Result<()> {
        let now = timestamp_millis()?;
        let connection = self
            .connection
            .lock()
            .map_err(|_| JobError::StorePoisoned)?;
        connection.execute(
            "INSERT INTO job_failures (job_id, stage, source, message, timestamp_millis)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![job_id, stage.map(JobStage::as_str), source, message, now],
        )?;
        Ok(())
    }

    pub fn add_artifact(&self, job_id: i64, artifact: &JobArtifact) -> Result<()> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| JobError::StorePoisoned)?;
        connection.execute(
            "INSERT INTO job_artifacts (job_id, name, relative_path, content_type)
             VALUES (?1, ?2, ?3, ?4)",
            params![
                job_id,
                artifact.name,
                artifact.relative_path,
                artifact.content_type
            ],
        )?;
        Ok(())
    }

    /// Settles jobs that were still `queued`/`running` when the process died.
    ///
    /// Workers live only in memory, so after a restart nothing can advance such
    /// a job; leaving it `running` would report a permanent zombie to clients.
    /// Returns the identifiers that were marked as interrupted.
    pub fn recover_interrupted_jobs(&self, message: &str) -> Result<Vec<i64>> {
        let mut connection = self
            .connection
            .lock()
            .map_err(|_| JobError::StorePoisoned)?;
        let ids = {
            let mut statement = connection
                .prepare("SELECT id FROM jobs WHERE status IN ('queued', 'running') ORDER BY id")?;
            statement
                .query_map([], |row| row.get::<_, i64>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?
        };
        if ids.is_empty() {
            return Ok(ids);
        }

        let now = timestamp_millis()?;
        let transaction = connection.transaction()?;
        for id in &ids {
            transaction.execute(
                "UPDATE jobs SET status = ?1, updated_at_millis = ?2, error = ?3 WHERE id = ?4",
                params![JobStatus::Failed.as_str(), now, message, id],
            )?;
            transaction.execute(
                "INSERT INTO job_events
                    (job_id, kind, message, timestamp_millis)
                 VALUES (?1, ?2, ?3, ?4)",
                params![id, JobEventKind::Failed.as_str(), message, now],
            )?;
        }
        transaction.commit()?;
        Ok(ids)
    }

    pub fn get_job(&self, id: i64) -> Result<Option<JobRecord>> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| JobError::StorePoisoned)?;
        let Some((prompt, status, created_at_millis, updated_at_millis, error)) = connection
            .query_row(
                "SELECT prompt, status, created_at_millis, updated_at_millis, error
                 FROM jobs WHERE id = ?1",
                [id],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, i64>(2)?,
                        row.get::<_, i64>(3)?,
                        row.get::<_, Option<String>>(4)?,
                    ))
                },
            )
            .optional()?
        else {
            return Ok(None);
        };
        let status = JobStatus::from_str(&status)
            .ok_or_else(|| JobError::InvalidData(format!("unknown job status {status:?}")))?;

        let events = {
            let mut statement = connection.prepare(
                "SELECT sequence, kind, stage, message, completed, total, timestamp_millis
                 FROM job_events WHERE job_id = ?1 ORDER BY sequence",
            )?;
            let rows = statement
                .query_map([id], |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, Option<String>>(2)?,
                        row.get::<_, String>(3)?,
                        row.get::<_, Option<i64>>(4)?,
                        row.get::<_, Option<i64>>(5)?,
                        row.get::<_, i64>(6)?,
                    ))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            rows.into_iter()
                .map(
                    |(sequence, kind, stage, message, completed, total, timestamp_millis)| {
                        Ok(JobEvent {
                            sequence,
                            kind: JobEventKind::from_str(&kind).ok_or_else(|| {
                                JobError::InvalidData(format!("unknown job event kind {kind:?}"))
                            })?,
                            stage: stage
                                .map(|stage| {
                                    JobStage::from_str(&stage).ok_or_else(|| {
                                        JobError::InvalidData(format!(
                                            "unknown job stage {stage:?}"
                                        ))
                                    })
                                })
                                .transpose()?,
                            message,
                            completed,
                            total,
                            timestamp_millis,
                        })
                    },
                )
                .collect::<Result<Vec<_>>>()?
        };

        let failures = {
            let mut statement = connection.prepare(
                "SELECT stage, source, message, timestamp_millis
                 FROM job_failures WHERE job_id = ?1 ORDER BY id",
            )?;
            let rows = statement
                .query_map([id], |row| {
                    Ok((
                        row.get::<_, Option<String>>(0)?,
                        row.get::<_, Option<String>>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, i64>(3)?,
                    ))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            rows.into_iter()
                .map(|(stage, source, message, timestamp_millis)| {
                    Ok(JobFailure {
                        stage: stage
                            .map(|stage| {
                                JobStage::from_str(&stage).ok_or_else(|| {
                                    JobError::InvalidData(format!("unknown job stage {stage:?}"))
                                })
                            })
                            .transpose()?,
                        source,
                        message,
                        timestamp_millis,
                    })
                })
                .collect::<Result<Vec<_>>>()?
        };

        let artifacts = {
            let mut statement = connection.prepare(
                "SELECT name, relative_path, content_type
                 FROM job_artifacts WHERE job_id = ?1 ORDER BY id",
            )?;
            statement
                .query_map([id], |row| {
                    Ok(JobArtifact {
                        name: row.get(0)?,
                        relative_path: row.get(1)?,
                        content_type: row.get(2)?,
                    })
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?
        };

        Ok(Some(JobRecord {
            id,
            prompt,
            status,
            created_at_millis,
            updated_at_millis,
            error,
            events,
            failures,
            artifacts,
        }))
    }
}

pub(crate) fn timestamp_millis() -> Result<i64> {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| JobError::Clock(error.to_string()))?
        .as_millis();
    i64::try_from(millis).map_err(|error| JobError::Clock(error.to_string()))
}
