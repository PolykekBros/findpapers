use crate::{
    FilesystemArtifactStore, FullTextDownloader, JobError, JobEventKind, JobStage, JobStatus,
    PipelineConfig, Result, SqliteJobStore, fulltext,
};
use paper_finder::{PaperFinder, SearchQuery};
use paper_models::{Paper, RelevanceAssessment};
use paper_parsing::{PaperDownloader, PaperParser};
use paper_report::PdfCompiler;
use paper_review::{AgentBackend, PaperReviewService};
use std::{collections::HashMap, sync::Arc};
use tokio::sync::{Mutex, watch};

struct Components<B> {
    finder: PaperFinder,
    downloader: FullTextDownloader,
    parser: Arc<dyn PaperParser + Send + Sync>,
    reviewer: PaperReviewService<B>,
    pdf_compiler: PdfCompiler,
    pipeline: PipelineConfig,
}

struct ActiveJob {
    cancellation: watch::Sender<bool>,
    status: watch::Sender<JobStatus>,
}

struct JobInput {
    prompt: String,
    model: Option<String>,
}

pub struct ResearchJobService<B> {
    components: Arc<Components<B>>,
    store: Arc<SqliteJobStore>,
    artifacts: Arc<FilesystemArtifactStore>,
    active: Arc<Mutex<HashMap<i64, ActiveJob>>>,
    worker_errors: Arc<Mutex<HashMap<i64, String>>>,
}

impl<B> ResearchJobService<B>
where
    B: AgentBackend + 'static,
{
    pub fn new(
        finder: PaperFinder,
        downloader: impl PaperDownloader + 'static,
        parser: impl PaperParser + Send + Sync + 'static,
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

    /// Same construction with explicitly chosen selection limits (top-N and relevance threshold).
    #[allow(clippy::too_many_arguments)]
    pub fn with_pipeline_config(
        finder: PaperFinder,
        downloader: impl PaperDownloader + 'static,
        parser: impl PaperParser + Send + Sync + 'static,
        backend: B,
        store: Arc<SqliteJobStore>,
        artifacts: Arc<FilesystemArtifactStore>,
        pdf_compiler: PdfCompiler,
        pipeline: PipelineConfig,
    ) -> Self {
        Self::build(
            finder,
            downloader,
            parser,
            backend,
            store,
            artifacts,
            pdf_compiler,
            pipeline,
        )
    }

    /// Same construction with an explicitly chosen PDF compiler.
    pub fn with_pdf_compiler(
        finder: PaperFinder,
        downloader: impl PaperDownloader + 'static,
        parser: impl PaperParser + Send + Sync + 'static,
        backend: B,
        store: Arc<SqliteJobStore>,
        artifacts: Arc<FilesystemArtifactStore>,
        pdf_compiler: PdfCompiler,
    ) -> Self {
        Self::build(
            finder,
            downloader,
            parser,
            backend,
            store,
            artifacts,
            pdf_compiler,
            PipelineConfig::from_env(),
        )
    }

    /// Same construction with full-text fallback sources (open-access copies,
    /// publisher APIs) tried when a paper's PDF link cannot be downloaded.
    #[allow(clippy::too_many_arguments)]
    pub fn with_fulltext_fallbacks<D: PaperDownloader + 'static>(
        finder: PaperFinder,
        downloader: D,
        fulltext_sources: Vec<Arc<dyn paper_parsing::FullTextSource>>,
        parser: impl PaperParser + Send + Sync + 'static,
        backend: B,
        store: Arc<SqliteJobStore>,
        artifacts: Arc<FilesystemArtifactStore>,
        pdf_compiler: PdfCompiler,
        pipeline: PipelineConfig,
    ) -> Self {
        let downloader = if fulltext_sources.is_empty() {
            fulltext::plain(downloader)
        } else {
            fulltext::with_fallbacks(paper_parsing::FallbackDownloader::new(
                downloader,
                fulltext_sources,
            ))
        };
        Self::build_with_downloader(
            finder, downloader, parser, backend, store, artifacts, pdf_compiler, pipeline,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn build(
        finder: PaperFinder,
        downloader: impl PaperDownloader + 'static,
        parser: impl PaperParser + Send + Sync + 'static,
        backend: B,
        store: Arc<SqliteJobStore>,
        artifacts: Arc<FilesystemArtifactStore>,
        pdf_compiler: PdfCompiler,
        pipeline: PipelineConfig,
    ) -> Self {
        Self::build_with_downloader(
            finder,
            fulltext::plain(downloader),
            parser,
            backend,
            store,
            artifacts,
            pdf_compiler,
            pipeline,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn build_with_downloader(
        finder: PaperFinder,
        downloader: FullTextDownloader,
        parser: impl PaperParser + Send + Sync + 'static,
        backend: B,
        store: Arc<SqliteJobStore>,
        artifacts: Arc<FilesystemArtifactStore>,
        pdf_compiler: PdfCompiler,
        pipeline: PipelineConfig,
    ) -> Self {
        let reviewer =
            PaperReviewService::new(backend).with_min_relevance(pipeline.min_relevance_percent);
        Self {
            components: Arc::new(Components {
                finder,
                downloader,
                parser: Arc::new(parser),
                reviewer,
                pdf_compiler,
                pipeline,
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

async fn run_pipeline<B>(
    job_id: i64,
    input: JobInput,
    components: Arc<Components<B>>,
    store: Arc<SqliteJobStore>,
    artifacts: Arc<FilesystemArtifactStore>,
    cancellation: watch::Receiver<bool>,
    status: watch::Sender<JobStatus>,
) -> Result<JobStatus>
where
    B: AgentBackend + 'static,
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

    // Screening decides which candidates are worth a full-text review: it reads only titles and
    // abstracts, so irrelevant hits never cost a download, a parse, or a model call.
    let max_reviewed = components.pipeline.max_reviewed;
    progress(
        &store,
        job_id,
        JobStage::Screening,
        &format!(
            "Screening {} candidates down to the {max_reviewed} most relevant",
            ranked.papers.len()
        ),
    )?;
    let screening = match model.as_deref() {
        Some(model) => {
            components
                .reviewer
                .screen_relevance_with_model(&brief, &ranked.papers, max_reviewed, model)
                .await
        }
        None => {
            components
                .reviewer
                .screen_relevance(&brief, &ranked.papers, max_reviewed)
                .await
        }
    };
    let assessments: Vec<RelevanceAssessment> = match screening {
        Ok(assessments) => assessments,
        Err(error) => {
            record_failure(
                &store,
                job_id,
                JobStage::Screening,
                "agent_backend",
                &error.to_string(),
            )?;
            // Without verdicts the ranking order is all that is left; keep the top of it.
            ranked
                .papers
                .iter()
                .take(max_reviewed)
                .map(|paper| RelevanceAssessment {
                    paper_id: paper.id.clone(),
                    relevance_percent: 100,
                    reason: "provider ranking: relevance screening failed".to_string(),
                })
                .collect()
        }
    };
    if assessments.is_empty() {
        record_failure(
            &store,
            job_id,
            JobStage::Screening,
            "screening",
            "no retrieved paper was judged relevant to the request",
        )?;
        return Ok(JobStatus::Failed);
    }
    let selected: Vec<Paper> = assessments
        .iter()
        .filter_map(|assessment| {
            ranked
                .papers
                .iter()
                .find(|paper| paper.id == assessment.paper_id)
                .cloned()
        })
        .collect();
    save_artifact(
        &store,
        &artifacts,
        job_id,
        "relevance-screening.json",
        "application/json",
        &serde_json::to_vec_pretty(&assessments)?,
    )
    .await?;
    store.append_event(
        job_id,
        JobEventKind::Progress,
        Some(JobStage::Screening),
        &format!("Selected {} papers for full-text review", selected.len()),
        None,
        None,
    )?;
    if is_cancelled(&cancellation) {
        return Ok(JobStatus::Cancelled);
    }

    let mut parsed_papers = Vec::new();
    let paper_count = selected.len() as i64;
    for (index, paper) in selected.into_iter().enumerate() {
        if is_cancelled(&cancellation) {
            return Ok(JobStatus::Cancelled);
        }
        progress(
            &store,
            job_id,
            JobStage::Downloading,
            &format!("Downloading paper {} of {paper_count}", index + 1),
        )?;
        let parsed = match components
            .downloader
            .download_parsed(&paper, Arc::clone(&components.parser))
            .await
        {
            Ok(parsed) => parsed,
            Err(error) => {
                let stage = match error {
                    paper_parsing::Error::Parse(_) | paper_parsing::Error::NoText => {
                        JobStage::Parsing
                    }
                    _ => JobStage::Downloading,
                };
                record_failure(&store, job_id, stage, &paper.id, &error.to_string())?;
                continue;
            }
        };
        if is_cancelled(&cancellation) {
            return Ok(JobStatus::Cancelled);
        }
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
        // A report nobody can trust is worse than no report: the job says what failed and
        // deliberately leaves no Markdown/HTML/PDF artifacts behind.
        Err(error) => return fail_without_report(&store, job_id, &error.to_string()),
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
        let detail = report
            .failures
            .first()
            .map(|failure| format!("{}: {}", failure.target, failure.message))
            .unwrap_or_else(|| "the model returned no paper reviews".to_string());
        return fail_without_report(&store, job_id, &detail);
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
        "Rendering the report table and compiling the PDF",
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

/// Ends a job whose model review did not produce usable content.
///
/// The user is told what failed through the job error and events, and no report file is written,
/// because an unreviewed table looks like a finished report while carrying no verified claims.
fn fail_without_report(store: &SqliteJobStore, job_id: i64, reason: &str) -> Result<JobStatus> {
    let message = format!("no usable model review of the papers — no report was produced: {reason}");
    store.append_event(
        job_id,
        JobEventKind::Warning,
        Some(JobStage::Reviewing),
        &message,
        None,
        None,
    )?;
    // Returning an error (instead of Ok(Failed)) makes the worker persist the message in the
    // job's `error` field, which is what API clients and the CLI show to the user.
    Err(JobError::Pipeline(message))
}

/// Persists the Markdown/HTML/PDF report trio; a compiler failure is recorded as
/// a stage failure instead of discarding the rendered report.
async fn save_report_artifacts<B>(
    store: &SqliteJobStore,
    artifacts: &FilesystemArtifactStore,
    job_id: i64,
    view: &paper_report::ResearchReport,
    components: &Components<B>,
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
