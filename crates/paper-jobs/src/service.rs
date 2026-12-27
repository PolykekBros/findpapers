use crate::{
    FilesystemArtifactStore, JobError, JobEventKind, JobStage, JobStatus, Result, SqliteJobStore,
};
use paper_finder::{PaperFinder, SearchQuery};
use paper_parsing::{PaperDownloader, PaperParser};
use paper_report::PdfCompiler;
use paper_review::{AgentBackend, PaperReviewService};
use std::{collections::HashMap, sync::Arc};
use tokio::sync::{Mutex, watch};

struct Components<B, D, P> {
    finder: PaperFinder,
    downloader: D,
    parser: P,
    reviewer: PaperReviewService<B>,
    pdf_compiler: PdfCompiler,
}

struct ActiveJob {
    cancellation: watch::Sender<bool>,
    status: watch::Sender<JobStatus>,
}

struct JobInput {
    prompt: String,
    model: Option<String>,
}

pub struct ResearchJobService<B, D, P> {
    components: Arc<Components<B, D, P>>,
    store: Arc<SqliteJobStore>,
    artifacts: Arc<FilesystemArtifactStore>,
    active: Arc<Mutex<HashMap<i64, ActiveJob>>>,
    worker_errors: Arc<Mutex<HashMap<i64, String>>>,
}

impl<B, D, P> ResearchJobService<B, D, P>
where
    B: AgentBackend + 'static,
    D: PaperDownloader + Send + Sync + 'static,
    P: PaperParser + Send + Sync + 'static,
{
    pub fn new(
        finder: PaperFinder,
        downloader: D,
        parser: P,
        backend: B,
        store: Arc<SqliteJobStore>,
        artifacts: Arc<FilesystemArtifactStore>,
    ) -> Self {
        Self::with_pdf_compiler(
            finder,
            downloader,
            parser,
            backend,
            store,
            artifacts,
            PdfCompiler::from_env(),
        )
    }

    /// Same construction with an explicitly chosen PDF compiler.
    pub fn with_pdf_compiler(
        finder: PaperFinder,
        downloader: D,
        parser: P,
        backend: B,
        store: Arc<SqliteJobStore>,
        artifacts: Arc<FilesystemArtifactStore>,
        pdf_compiler: PdfCompiler,
    ) -> Self {
        Self {
            components: Arc::new(Components {
                finder,
                downloader,
                parser,
                reviewer: PaperReviewService::new(backend),
                pdf_compiler,
            }),
            store,
            artifacts,
            active: Arc::new(Mutex::new(HashMap::new())),
            worker_errors: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub async fn submit(&self, prompt: impl Into<String>) -> Result<i64> {
        self.submit_with_model(prompt, None).await
    }

    pub async fn submit_with_model(
        &self,
        prompt: impl Into<String>,
        model: Option<String>,
    ) -> Result<i64> {
        let prompt = prompt.into();
        if prompt.trim().is_empty() {
            return Err(JobError::InvalidRequest(
                "research prompt must not be empty".to_string(),
            ));
        }
        if model
            .as_deref()
            .is_some_and(|model| model.trim().is_empty() || model.trim() != model)
        {
            return Err(JobError::InvalidRequest(
                "model must not be empty or contain surrounding whitespace".to_string(),
            ));
        }
        let job_id = self.store.create_job(&prompt)?;
        let (cancellation, cancellation_rx) = watch::channel(false);
        let (status, _) = watch::channel(JobStatus::Queued);
        self.active.lock().await.insert(
            job_id,
            ActiveJob {
                cancellation,
                status: status.clone(),
            },
        );

        let components = Arc::clone(&self.components);
        let store = Arc::clone(&self.store);
        let artifacts = Arc::clone(&self.artifacts);
        let active = Arc::clone(&self.active);
        let worker_errors = Arc::clone(&self.worker_errors);
        let prompt_for_worker = prompt.clone();
        let model_for_worker = model;
        let worker_status = status.clone();
        let worker = tokio::spawn(async move {
            run_pipeline(
                job_id,
                JobInput {
                    prompt: prompt_for_worker,
                    model: model_for_worker,
                },
                components,
                store,
                artifacts,
                cancellation_rx,
                worker_status,
            )
            .await
        });

        let store = Arc::clone(&self.store);
        tokio::spawn(async move {
            let outcome = match worker.await {
                Ok(outcome) => outcome,
                Err(error) => Err(JobError::InvalidData(format!(
                    "job worker task failed: {error}"
                ))),
            };
            let final_status = match outcome {
                Ok(status) => match finalize_job(&store, job_id, status, None) {
                    Ok(()) => status,
                    Err(error) => {
                        worker_errors.lock().await.insert(job_id, error.to_string());
                        JobStatus::Failed
                    }
                },
                Err(error) => {
                    let message = error.to_string();
                    match finalize_job(&store, job_id, JobStatus::Failed, Some(&message)) {
                        Ok(()) => JobStatus::Failed,
                        Err(finalize_error) => {
                            worker_errors.lock().await.insert(
                                job_id,
                                format!(
                                    "{message}; could not persist final status: {finalize_error}"
                                ),
                            );
                            JobStatus::Failed
                        }
                    }
                }
            };
            status.send_replace(final_status);
            active.lock().await.remove(&job_id);
        });

        Ok(job_id)
    }

    pub async fn cancel(&self, job_id: i64) -> Result<bool> {
        let active = self.active.lock().await;
        if let Some(job) = active.get(&job_id) {
            if job.status.borrow().is_terminal() {
                return Ok(false);
            }
            job.cancellation.send_replace(true);
            self.store.append_event(
                job_id,
                JobEventKind::CancellationRequested,
                None,
                "Cancellation requested; the job will stop at its next checkpoint",
                None,
                None,
            )?;
            return Ok(true);
        }

        let record = self
            .store
            .get_job(job_id)?
            .ok_or(JobError::NotFound(job_id))?;
        if record.status.is_terminal() {
            Ok(false)
        } else {
            Err(JobError::NotActive(job_id))
        }
    }

    pub async fn wait(&self, job_id: i64) -> Result<crate::JobRecord> {
        let mut status = self
            .active
            .lock()
            .await
            .get(&job_id)
            .map(|job| job.status.subscribe());
        if let Some(receiver) = status.as_mut() {
            while !receiver.borrow().is_terminal() {
                if receiver.changed().await.is_err() {
                    break;
                }
            }
        }
        if let Some(error) = self.worker_errors.lock().await.get(&job_id) {
            return Err(JobError::Worker(error.clone()));
        }
        self.store
            .get_job(job_id)?
            .ok_or(JobError::NotFound(job_id))
    }

    pub async fn get_job(&self, job_id: i64) -> Result<crate::JobRecord> {
        if let Some(error) = self.worker_errors.lock().await.get(&job_id) {
            return Err(JobError::Worker(error.clone()));
        }
        self.store
            .get_job(job_id)?
            .ok_or(JobError::NotFound(job_id))
    }

    pub async fn read_artifact(
        &self,
        job_id: i64,
        name: &str,
    ) -> Result<(crate::JobArtifact, Vec<u8>)> {
        let job = self.get_job(job_id).await?;
        let artifact = job
            .artifacts
            .iter()
            .find(|artifact| artifact.name == name)
            .ok_or_else(|| JobError::ArtifactNotFound {
                job_id,
                name: name.to_string(),
            })?;
        let contents = self.artifacts.read(artifact).await?;
        Ok((artifact.clone(), contents))
    }
}

async fn run_pipeline<B, D, P>(
    job_id: i64,
    input: JobInput,
    components: Arc<Components<B, D, P>>,
    store: Arc<SqliteJobStore>,
    artifacts: Arc<FilesystemArtifactStore>,
    cancellation: watch::Receiver<bool>,
    status: watch::Sender<JobStatus>,
) -> Result<JobStatus>
where
    B: AgentBackend + 'static,
    D: PaperDownloader + Send + Sync + 'static,
    P: PaperParser + Send + Sync + 'static,
{
    let JobInput { prompt, model } = input;
    store.set_status(job_id, JobStatus::Running, None)?;
    status.send_replace(JobStatus::Running);
    store.append_event(
        job_id,
        JobEventKind::Started,
        None,
        "Research job started",
        None,
        None,
    )?;
    if is_cancelled(&cancellation) {
        return Ok(JobStatus::Cancelled);
    }

    progress(
        &store,
        job_id,
        JobStage::Planning,
        "Planning research tasks",
    )?;
    let planning = match model.as_deref() {
        Some(model) => components.reviewer.plan_with_model(&prompt, model).await,
        None => components.reviewer.plan(&prompt).await,
    };
    let brief = match planning {
        Ok(brief) => brief,
        Err(error) => {
            record_failure(
                &store,
                job_id,
                JobStage::Planning,
                "agent_backend",
                &error.to_string(),
            )?;
            return Ok(JobStatus::Failed);
        }
    };
    if is_cancelled(&cancellation) {
        return Ok(JobStatus::Cancelled);
    }
    save_artifact(
        &store,
        &artifacts,
        job_id,
        "research-brief.json",
        "application/json",
        &serde_json::to_vec_pretty(&brief)?,
    )
    .await?;

    let mut candidates = Vec::new();
    let task_count = brief.search_tasks.len() as i64;
    for (index, task) in brief.search_tasks.iter().enumerate() {
        if is_cancelled(&cancellation) {
            return Ok(JobStatus::Cancelled);
        }
        progress(
            &store,
            job_id,
            JobStage::Searching,
            &format!("Searching task {} of {task_count}", index + 1),
        )?;
        let mut query = SearchQuery::new(task.query.clone());
        if let Some(max_results) = task.max_results {
            query = query.max_results(max_results);
        }
        if let Some(cutoff) = task.published_since {
            query = query.published_since(cutoff);
        }
        let results = components.finder.search_ranked(&query).await;
        if is_cancelled(&cancellation) {
            return Ok(JobStatus::Cancelled);
        }
        candidates.extend(results.results.papers);
        for failure in results.provider_errors {
            record_failure(
                &store,
                job_id,
                JobStage::Searching,
                failure.provider,
                &failure.message,
            )?;
        }
        store.append_event(
            job_id,
            JobEventKind::Progress,
            Some(JobStage::Searching),
            &format!("Search task {} completed", index + 1),
            Some((index + 1) as i64),
            Some(task_count),
        )?;
    }

    let ranked = PaperFinder::rank_papers(&SearchQuery::new(&prompt), candidates);
    save_artifact(
        &store,
        &artifacts,
        job_id,
        "search-results.json",
        "application/json",
        &serde_json::to_vec_pretty(&ranked)?,
    )
    .await?;
    if ranked.papers.is_empty() {
        let record = store.get_job(job_id)?.ok_or(JobError::NotFound(job_id))?;
        return Ok(if record.failures.is_empty() {
            JobStatus::Completed
        } else {
            JobStatus::Failed
        });
    }

    let mut parsed_papers = Vec::new();
    let paper_count = ranked.papers.len() as i64;
    for (index, paper) in ranked.papers.into_iter().enumerate() {
        if is_cancelled(&cancellation) {
            return Ok(JobStatus::Cancelled);
        }
        progress(
            &store,
            job_id,
            JobStage::Downloading,
            &format!("Downloading paper {} of {paper_count}", index + 1),
        )?;
        let pdf = match components.downloader.download(&paper).await {
            Ok(pdf) => pdf,
            Err(error) => {
                record_failure(
                    &store,
                    job_id,
                    JobStage::Downloading,
                    &paper.id,
                    &error.to_string(),
                )?;
                continue;
            }
        };
        if is_cancelled(&cancellation) {
            return Ok(JobStatus::Cancelled);
        }

        let parser = Arc::clone(&components);
        let paper_for_parse = paper.clone();
        let parsed =
            tokio::task::spawn_blocking(move || parser.parser.parse(paper_for_parse, &pdf)).await;
        let parsed = match parsed {
            Ok(Ok(parsed)) => parsed,
            Ok(Err(error)) => {
                record_failure(
                    &store,
                    job_id,
                    JobStage::Parsing,
                    &paper.id,
                    &error.to_string(),
                )?;
                continue;
            }
            Err(error) => {
                record_failure(
                    &store,
                    job_id,
                    JobStage::Parsing,
                    &paper.id,
                    &format!("parser task failed: {error}"),
                )?;
                continue;
            }
        };
        let artifact_name = format!("paper-{:04}.txt", index + 1);
        save_artifact(
            &store,
            &artifacts,
            job_id,
            &artifact_name,
            "text/plain; charset=utf-8",
            parsed.text.as_bytes(),
        )
        .await?;
        parsed_papers.push(parsed);
        store.append_event(
            job_id,
            JobEventKind::Progress,
            Some(JobStage::Parsing),
            &format!("Parsed paper {} of {paper_count}", index + 1),
            Some((index + 1) as i64),
            Some(paper_count),
        )?;
    }

    if is_cancelled(&cancellation) {
        return Ok(JobStatus::Cancelled);
    }
    if parsed_papers.is_empty() {
        let record = store.get_job(job_id)?.ok_or(JobError::NotFound(job_id))?;
        return Ok(if record.failures.is_empty() {
            JobStatus::Completed
        } else {
            JobStatus::Partial
        });
    }

    progress(
        &store,
        job_id,
        JobStage::Reviewing,
        "Reviewing papers, synthesizing themes, and checking references",
    )?;
    let review = match model.as_deref() {
        Some(model) => {
            components
                .reviewer
                .review_literature_with_model(&brief, &parsed_papers, model)
                .await
        }
        None => {
            components
                .reviewer
                .review_literature(&brief, &parsed_papers)
                .await
        }
    };
    let report = match review {
        Ok(report) => report,
        Err(error) => {
            record_failure(
                &store,
                job_id,
                JobStage::Reviewing,
                "agent_backend",
                &error.to_string(),
            )?;
            // Still deliver a bibliographic table so the run is not wasted.
            progress(
                &store,
                job_id,
                JobStage::Reporting,
                "Rendering a bibliographic table because the review failed",
            )?;
            let view = paper_report::build_metadata_report(
                &brief,
                &parsed_papers,
                paper_report::timestamp(),
            );
            save_report_artifacts(&store, &artifacts, job_id, &view, &components).await?;
            return Ok(JobStatus::Partial);
        }
    };
    // Per-paper problems were repaired or skipped inside the review; surface them as job
    // failures so the run reports Partial instead of silently dropping content.
    for failure in &report.failures {
        record_failure(
            &store,
            job_id,
            JobStage::Reviewing,
            &failure.target,
            &failure.message,
        )?;
    }
    if report.reviews.is_empty() {
        // Nothing survived the review; fall back to the metadata-only table.
        progress(
            &store,
            job_id,
            JobStage::Reporting,
            "Rendering a bibliographic table because no paper review succeeded",
        )?;
        let view =
            paper_report::build_metadata_report(&brief, &parsed_papers, paper_report::timestamp());
        save_report_artifacts(&store, &artifacts, job_id, &view, &components).await?;
        return Ok(JobStatus::Partial);
    }
    if is_cancelled(&cancellation) {
        return Ok(JobStatus::Cancelled);
    }
    save_artifact(
        &store,
        &artifacts,
        job_id,
        "review-report.json",
        "application/json",
        &serde_json::to_vec_pretty(&report)?,
    )
    .await?;
    if is_cancelled(&cancellation) {
        return Ok(JobStatus::Cancelled);
    }

    progress(
        &store,
        job_id,
        JobStage::Reporting,
        "Rendering the Russian report table and compiling the PDF",
    )?;
    let view =
        paper_report::build_report(&brief, &report, &parsed_papers, paper_report::timestamp());
    save_report_artifacts(&store, &artifacts, job_id, &view, &components).await?;

    let record = store.get_job(job_id)?.ok_or(JobError::NotFound(job_id))?;
    Ok(if record.failures.is_empty() {
        JobStatus::Completed
    } else {
        JobStatus::Partial
    })
}

/// Persists the Markdown/HTML/PDF report trio; a compiler failure is recorded as
/// a stage failure instead of discarding the rendered report.
async fn save_report_artifacts<B, D, P>(
    store: &SqliteJobStore,
    artifacts: &FilesystemArtifactStore,
    job_id: i64,
    view: &paper_report::ResearchReport,
    components: &Components<B, D, P>,
) -> Result<()> {
    let (rendered, compile_error) =
        paper_report::render_artifacts(view, &components.pdf_compiler).await;
    save_artifact(
        store,
        artifacts,
        job_id,
        "review-report.md",
        "text/markdown; charset=utf-8",
        &rendered.markdown,
    )
    .await?;
    save_artifact(
        store,
        artifacts,
        job_id,
        "review-report.html",
        "text/html; charset=utf-8",
        &rendered.html,
    )
    .await?;
    let compile_error =
        compile_error.filter(|error| !matches!(error, paper_report::ReportError::Disabled));
    if let Some(error) = compile_error {
        return record_failure(
            store,
            job_id,
            JobStage::Reporting,
            "pdf_compiler",
            &error.to_string(),
        );
    }
    match rendered.pdf {
        Some(pdf) => {
            save_artifact(
                store,
                artifacts,
                job_id,
                "review-report.pdf",
                "application/pdf",
                &pdf,
            )
            .await
        }
        None => Ok(()),
    }
}

async fn save_artifact(
    store: &SqliteJobStore,
    artifacts: &FilesystemArtifactStore,
    job_id: i64,
    name: &str,
    content_type: &str,
    contents: &[u8],
) -> Result<()> {
    let artifact = artifacts
        .write(job_id, name, content_type, contents)
        .await?;
    store.add_artifact(job_id, &artifact)
}

fn progress(store: &SqliteJobStore, job_id: i64, stage: JobStage, message: &str) -> Result<()> {
    store.append_event(
        job_id,
        JobEventKind::Progress,
        Some(stage),
        message,
        None,
        None,
    )?;
    Ok(())
}

fn record_failure(
    store: &SqliteJobStore,
    job_id: i64,
    stage: JobStage,
    source: &str,
    message: &str,
) -> Result<()> {
    store.append_failure(job_id, Some(stage), Some(source), message)?;
    store.append_event(
        job_id,
        JobEventKind::Warning,
        Some(stage),
        &format!("{source}: {message}"),
        None,
        None,
    )?;
    Ok(())
}

fn is_cancelled(cancellation: &watch::Receiver<bool>) -> bool {
    *cancellation.borrow()
}

fn finalize_job(
    store: &SqliteJobStore,
    job_id: i64,
    status: JobStatus,
    error: Option<&str>,
) -> Result<()> {
    if let Some(error) = error {
        store.append_failure(job_id, None, Some("pipeline"), error)?;
    }
    store.set_status(job_id, status, error)?;
    let kind = match status {
        JobStatus::Completed => JobEventKind::Completed,
        JobStatus::Partial => JobEventKind::Partial,
        JobStatus::Failed => JobEventKind::Failed,
        JobStatus::Cancelled => JobEventKind::Cancelled,
        JobStatus::Queued | JobStatus::Running => {
            return Err(JobError::InvalidData(
                "job cannot be finalized in a non-terminal state".to_string(),
            ));
        }
    };
    store.append_event(job_id, kind, None, status.as_str(), None, None)?;
    Ok(())
}
