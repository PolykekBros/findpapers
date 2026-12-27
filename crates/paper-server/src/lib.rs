use axum::{
    Json, Router,
    body::Body,
    extract::{DefaultBodyLimit, Path, Query, State},
    http::{
        HeaderValue, Request, Response, StatusCode,
        header::{AUTHORIZATION, CONTENT_TYPE},
    },
    middleware::{self, Next},
    response::{
        IntoResponse, Sse,
        sse::{Event, KeepAlive},
    },
    routing::{get, post},
};
use futures_util::stream::{self, Stream};
use paper_jobs::{JobArtifact, JobError, JobEvent, JobRecord, ResearchJobService};
use serde::{Deserialize, Serialize};
use std::{collections::VecDeque, future::Future, pin::Pin, sync::Arc, time::Duration};
use thiserror::Error;
use tokio::{
    net::TcpListener,
    sync::{Mutex, Semaphore},
    time::Instant,
};

pub type JobApiFuture<'a, T> = Pin<Box<dyn Future<Output = paper_jobs::Result<T>> + Send + 'a>>;

pub trait JobApi: Send + Sync {
    fn submit(&self, prompt: String, model: Option<String>) -> JobApiFuture<'_, i64>;
    fn get_job(&self, job_id: i64) -> JobApiFuture<'_, JobRecord>;
    fn cancel(&self, job_id: i64) -> JobApiFuture<'_, bool>;
    fn wait(&self, job_id: i64) -> JobApiFuture<'_, JobRecord>;
    fn read_artifact(&self, job_id: i64, name: String) -> JobApiFuture<'_, (JobArtifact, Vec<u8>)>;
}

impl<B, D, P> JobApi for ResearchJobService<B, D, P>
where
    B: paper_review::AgentBackend + 'static,
    D: paper_parsing::PaperDownloader + Send + Sync + 'static,
    P: paper_parsing::PaperParser + Send + Sync + 'static,
{
    fn submit(&self, prompt: String, model: Option<String>) -> JobApiFuture<'_, i64> {
        Box::pin(async move { ResearchJobService::submit_with_model(self, prompt, model).await })
    }

    fn get_job(&self, job_id: i64) -> JobApiFuture<'_, JobRecord> {
        Box::pin(async move { ResearchJobService::get_job(self, job_id).await })
    }

    fn cancel(&self, job_id: i64) -> JobApiFuture<'_, bool> {
        Box::pin(async move { ResearchJobService::cancel(self, job_id).await })
    }

    fn wait(&self, job_id: i64) -> JobApiFuture<'_, JobRecord> {
        Box::pin(async move { ResearchJobService::wait(self, job_id).await })
    }

    fn read_artifact(&self, job_id: i64, name: String) -> JobApiFuture<'_, (JobArtifact, Vec<u8>)> {
        Box::pin(async move { ResearchJobService::read_artifact(self, job_id, &name).await })
    }
}

#[derive(Clone)]
pub struct ServerConfig {
    pub api_key: String,
    pub requests_per_minute: u32,
    pub max_concurrent_jobs: usize,
    pub max_concurrent_sse_streams: usize,
    pub max_prompt_bytes: usize,
    pub sse_poll_interval: Duration,
}

impl ServerConfig {
    pub fn new(api_key: impl Into<String>) -> Self {
        Self {
            api_key: api_key.into(),
            requests_per_minute: 120,
            max_concurrent_jobs: 4,
            max_concurrent_sse_streams: 32,
            max_prompt_bytes: 16 * 1024,
            sse_poll_interval: Duration::from_millis(500),
        }
    }

    fn validate(&self) -> Result<(), ServerError> {
        if self.api_key.trim() != self.api_key || self.api_key.len() < 32 {
            return Err(ServerError::InvalidConfig(
                "API key must contain at least 32 non-whitespace bytes".to_string(),
            ));
        }
        if self.requests_per_minute == 0
            || self.max_concurrent_jobs == 0
            || self.max_concurrent_sse_streams == 0
            || self.max_prompt_bytes == 0
            || self.sse_poll_interval.is_zero()
        {
            return Err(ServerError::InvalidConfig(
                "request, job, prompt, and SSE limits must be greater than zero".to_string(),
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Error)]
pub enum ServerError {
    #[error("invalid server configuration: {0}")]
    InvalidConfig(String),
    #[error("server I/O: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Clone)]
struct AppState {
    jobs: Arc<dyn JobApi>,
    config: Arc<ServerConfig>,
    rate_window: Arc<Mutex<RateWindow>>,
    job_slots: Arc<Semaphore>,
    sse_slots: Arc<Semaphore>,
}

struct RateWindow {
    started_at: Instant,
    request_count: u32,
}

impl AppState {
    async fn allow_request(&self) -> bool {
        let mut window = self.rate_window.lock().await;
        if window.started_at.elapsed() >= Duration::from_secs(60) {
            window.started_at = Instant::now();
            window.request_count = 0;
        }
        if window.request_count >= self.config.requests_per_minute {
            return false;
        }
        window.request_count += 1;
        true
    }
}

pub fn router<J>(jobs: Arc<J>, config: ServerConfig) -> Result<Router, ServerError>
where
    J: JobApi + 'static,
{
    config.validate()?;
    let max_request_bytes = config
        .max_prompt_bytes
        .saturating_mul(6)
        .saturating_add(128);
    let state = AppState {
        jobs,
        job_slots: Arc::new(Semaphore::new(config.max_concurrent_jobs)),
        sse_slots: Arc::new(Semaphore::new(config.max_concurrent_sse_streams)),
        rate_window: Arc::new(Mutex::new(RateWindow {
            started_at: Instant::now(),
            request_count: 0,
        })),
        config: Arc::new(config),
    };

    Ok(Router::new()
        .route("/health", get(health))
        .route("/jobs", post(create_job))
        .route("/jobs/{job_id}", get(get_job).delete(cancel_job))
        .route("/jobs/{job_id}/events", get(job_events))
        .route("/jobs/{job_id}/artifacts/{name}", get(get_artifact))
        .layer(DefaultBodyLimit::max(max_request_bytes))
        .layer(middleware::from_fn_with_state(
            state.clone(),
            authenticate_and_limit,
        ))
        .with_state(state))
}

async fn health() -> Json<HealthResponse> {
    Json(HealthResponse { status: "ok" })
}

#[derive(Serialize)]
struct HealthResponse {
    status: &'static str,
}

pub async fn serve<J>(
    listener: TcpListener,
    jobs: Arc<J>,
    config: ServerConfig,
) -> Result<(), ServerError>
where
    J: JobApi + 'static,
{
    axum::serve(listener, router(jobs, config)?)
        .await
        .map_err(ServerError::Io)
}

async fn authenticate_and_limit(
    State(state): State<AppState>,
    request: Request<Body>,
    next: Next,
) -> Response<Body> {
    if request.uri().path() == "/health" && request.method() == axum::http::Method::GET {
        return next.run(request).await;
    }
    let provided = request
        .headers()
        .get(AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "));
    let authorized = provided.is_some_and(|provided| {
        let expected = state.config.api_key.as_bytes();
        let provided = provided.as_bytes();
        expected.len() == provided.len()
            && expected
                .iter()
                .zip(provided)
                .fold(0_u8, |difference, (left, right)| {
                    difference | (left ^ right)
                })
                == 0
    });
    if !authorized {
        return api_error(StatusCode::UNAUTHORIZED, "a valid bearer token is required");
    }
    if !state.allow_request().await {
        return api_error(StatusCode::TOO_MANY_REQUESTS, "request rate limit exceeded");
    }
    next.run(request).await
}

#[derive(Debug, Deserialize)]
struct CreateJobRequest {
    prompt: String,
    #[serde(default)]
    model: Option<String>,
}

#[derive(Debug, Serialize)]
struct CreateJobResponse {
    id: i64,
}

async fn create_job(
    State(state): State<AppState>,
    Json(request): Json<CreateJobRequest>,
) -> Result<impl IntoResponse, ApiError> {
    if request.prompt.len() > state.config.max_prompt_bytes {
        return Err(ApiError::PayloadTooLarge);
    }
    if request
        .model
        .as_deref()
        .is_some_and(|model| model.trim().is_empty() || model.trim() != model)
    {
        return Err(ApiError::Job(JobError::InvalidRequest(
            "model must not be empty or contain surrounding whitespace".to_string(),
        )));
    }
    let permit = Arc::clone(&state.job_slots)
        .try_acquire_owned()
        .map_err(|_| ApiError::TooManyJobs)?;
    let id = state.jobs.submit(request.prompt, request.model).await?;
    let jobs = Arc::clone(&state.jobs);
    tokio::spawn(async move {
        if let Err(error) = jobs.wait(id).await {
            eprintln!("paper-server could not observe job {id} completion: {error}");
        }
        drop(permit);
    });
    Ok((StatusCode::CREATED, Json(CreateJobResponse { id })))
}

async fn get_job(
    State(state): State<AppState>,
    Path(job_id): Path<i64>,
) -> Result<Json<JobRecord>, ApiError> {
    Ok(Json(state.jobs.get_job(job_id).await?))
}

#[derive(Debug, Serialize)]
struct CancelJobResponse {
    cancellation_requested: bool,
}

async fn cancel_job(
    State(state): State<AppState>,
    Path(job_id): Path<i64>,
) -> Result<Json<CancelJobResponse>, ApiError> {
    Ok(Json(CancelJobResponse {
        cancellation_requested: state.jobs.cancel(job_id).await?,
    }))
}

#[derive(Debug, Deserialize)]
struct EventQuery {
    after: Option<i64>,
}

async fn job_events(
    State(state): State<AppState>,
    Path(job_id): Path<i64>,
    Query(query): Query<EventQuery>,
) -> Result<impl IntoResponse, ApiError> {
    if query.after.is_some_and(|sequence| sequence < 0) {
        return Err(ApiError::InvalidQuery);
    }
    state.jobs.get_job(job_id).await?;
    let permit = Arc::clone(&state.sse_slots)
        .try_acquire_owned()
        .map_err(|_| ApiError::TooManyStreams)?;
    let stream = make_event_stream(state, job_id, query.after.unwrap_or(0), permit);
    Ok(Sse::new(stream).keep_alive(KeepAlive::default()))
}

struct EventStreamState {
    state: AppState,
    job_id: i64,
    last_sequence: i64,
    pending: VecDeque<JobEvent>,
    terminal: bool,
    _permit: tokio::sync::OwnedSemaphorePermit,
}

fn make_event_stream(
    state: AppState,
    job_id: i64,
    after_sequence: i64,
    permit: tokio::sync::OwnedSemaphorePermit,
) -> impl Stream<Item = Result<Event, std::convert::Infallible>> + Send {
    stream::unfold(
        EventStreamState {
            state,
            job_id,
            last_sequence: after_sequence,
            pending: VecDeque::new(),
            terminal: false,
            _permit: permit,
        },
        |mut stream_state| async move {
            loop {
                if let Some(event) = stream_state.pending.pop_front() {
                    stream_state.last_sequence = event.sequence;
                    let data = match serde_json::to_string(&event) {
                        Ok(data) => data,
                        Err(error) => {
                            let event = Event::default()
                                .event("error")
                                .data(format!("could not serialize job event: {error}"));
                            return Some((Ok(event), stream_state));
                        }
                    };
                    let event = Event::default()
                        .id(event.sequence.to_string())
                        .event("job_event")
                        .data(data);
                    return Some((Ok(event), stream_state));
                }

                if stream_state.terminal {
                    return None;
                }

                match stream_state.state.jobs.get_job(stream_state.job_id).await {
                    Ok(job) => {
                        stream_state.pending.extend(
                            job.events
                                .into_iter()
                                .filter(|event| event.sequence > stream_state.last_sequence),
                        );
                        stream_state.terminal = is_terminal(job.status);
                        if stream_state.pending.is_empty() {
                            if stream_state.terminal {
                                return None;
                            }
                            tokio::time::sleep(stream_state.state.config.sse_poll_interval).await;
                        }
                    }
                    Err(error) => {
                        let event = Event::default().event("error").data(error.to_string());
                        return Some((
                            Ok(event),
                            EventStreamState {
                                terminal: true,
                                ..stream_state
                            },
                        ));
                    }
                }
            }
        },
    )
}

async fn get_artifact(
    State(state): State<AppState>,
    Path((job_id, name)): Path<(i64, String)>,
) -> Result<Response<Body>, ApiError> {
    let (artifact, contents) = state.jobs.read_artifact(job_id, name).await?;
    let content_type = HeaderValue::from_str(&artifact.content_type)
        .map_err(|_| ApiError::InvalidArtifactContentType)?;
    Response::builder()
        .status(StatusCode::OK)
        .header(CONTENT_TYPE, content_type)
        .body(Body::from(contents))
        .map_err(|_| ApiError::InvalidArtifactContentType)
}

fn is_terminal(status: paper_jobs::JobStatus) -> bool {
    matches!(
        status,
        paper_jobs::JobStatus::Completed
            | paper_jobs::JobStatus::Partial
            | paper_jobs::JobStatus::Failed
            | paper_jobs::JobStatus::Cancelled
    )
}

#[derive(Debug, Error)]
enum ApiError {
    #[error(transparent)]
    Job(#[from] JobError),
    #[error("prompt exceeds the configured size limit")]
    PayloadTooLarge,
    #[error("maximum concurrent jobs reached")]
    TooManyJobs,
    #[error("maximum concurrent event streams reached")]
    TooManyStreams,
    #[error("event sequence must not be negative")]
    InvalidQuery,
    #[error("stored artifact has an invalid content type")]
    InvalidArtifactContentType,
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response<Body> {
        let status = match self {
            Self::Job(JobError::NotFound(_)) | Self::Job(JobError::ArtifactNotFound { .. }) => {
                StatusCode::NOT_FOUND
            }
            Self::Job(JobError::InvalidRequest(_)) | Self::InvalidQuery => StatusCode::BAD_REQUEST,
            Self::Job(JobError::NotActive(_)) => StatusCode::CONFLICT,
            Self::PayloadTooLarge => StatusCode::PAYLOAD_TOO_LARGE,
            Self::TooManyJobs => StatusCode::TOO_MANY_REQUESTS,
            Self::TooManyStreams => StatusCode::TOO_MANY_REQUESTS,
            Self::InvalidArtifactContentType | Self::Job(_) => StatusCode::INTERNAL_SERVER_ERROR,
        };
        api_error(status, &self.to_string())
    }
}

fn api_error(status: StatusCode, message: &str) -> Response<Body> {
    let body = serde_json::json!({ "error": message });
    (status, [(CONTENT_TYPE, "application/json")], Json(body)).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::Request;
    use http_body_util::BodyExt;
    use paper_jobs::{JobEventKind, JobFailure, JobStage, JobStatus};
    use std::{
        collections::HashMap,
        sync::atomic::{AtomicI64, Ordering},
    };
    use tokio::sync::Mutex;
    use tower::ServiceExt;

    type ArtifactFixture = (JobArtifact, Vec<u8>);

    struct MockJobs {
        next_id: AtomicI64,
        jobs: Mutex<HashMap<i64, JobRecord>>,
        artifacts: Mutex<HashMap<(i64, String), ArtifactFixture>>,
        submitted_models: Mutex<Vec<Option<String>>>,
    }

    impl MockJobs {
        fn new(initial: Vec<JobRecord>) -> Self {
            Self {
                next_id: AtomicI64::new(1),
                jobs: Mutex::new(initial.into_iter().map(|job| (job.id, job)).collect()),
                artifacts: Mutex::new(HashMap::new()),
                submitted_models: Mutex::new(Vec::new()),
            }
        }
    }

    impl JobApi for MockJobs {
        fn submit(&self, prompt: String, model: Option<String>) -> JobApiFuture<'_, i64> {
            Box::pin(async move {
                if prompt.trim().is_empty() {
                    return Err(JobError::InvalidRequest("empty prompt".to_string()));
                }
                self.submitted_models.lock().await.push(model);
                let id = self.next_id.fetch_add(1, Ordering::SeqCst);
                self.jobs
                    .lock()
                    .await
                    .insert(id, job_record(id, JobStatus::Queued));
                Ok(id)
            })
        }

        fn get_job(&self, job_id: i64) -> JobApiFuture<'_, JobRecord> {
            Box::pin(async move {
                self.jobs
                    .lock()
                    .await
                    .get(&job_id)
                    .cloned()
                    .ok_or(JobError::NotFound(job_id))
            })
        }

        fn cancel(&self, job_id: i64) -> JobApiFuture<'_, bool> {
            Box::pin(async move {
                let mut jobs = self.jobs.lock().await;
                let job = jobs.get_mut(&job_id).ok_or(JobError::NotFound(job_id))?;
                let cancelled = !is_terminal(job.status);
                if cancelled {
                    job.status = JobStatus::Cancelled;
                }
                Ok(cancelled)
            })
        }

        fn wait(&self, _job_id: i64) -> JobApiFuture<'_, JobRecord> {
            Box::pin(async move { std::future::pending::<paper_jobs::Result<JobRecord>>().await })
        }

        fn read_artifact(
            &self,
            job_id: i64,
            name: String,
        ) -> JobApiFuture<'_, (JobArtifact, Vec<u8>)> {
            Box::pin(async move {
                self.artifacts
                    .lock()
                    .await
                    .get(&(job_id, name.clone()))
                    .cloned()
                    .ok_or(JobError::ArtifactNotFound { job_id, name })
            })
        }
    }

    fn job_record(id: i64, status: JobStatus) -> JobRecord {
        JobRecord {
            id,
            prompt: "mock prompt".to_string(),
            status,
            created_at_millis: 1,
            updated_at_millis: 1,
            error: None,
            events: vec![JobEvent {
                sequence: 1,
                kind: JobEventKind::Queued,
                stage: Some(JobStage::Planning),
                message: "queued".to_string(),
                completed: None,
                total: None,
                timestamp_millis: 1,
            }],
            failures: Vec::<JobFailure>::new(),
            artifacts: Vec::new(),
        }
    }

    fn test_router(
        jobs: Arc<MockJobs>,
        requests_per_minute: u32,
        max_concurrent_jobs: usize,
        max_concurrent_sse_streams: usize,
        max_prompt_bytes: usize,
    ) -> Router {
        let mut config = ServerConfig::new("test-api-key-that-is-at-least-32-bytes");
        config.requests_per_minute = requests_per_minute;
        config.max_concurrent_jobs = max_concurrent_jobs;
        config.max_concurrent_sse_streams = max_concurrent_sse_streams;
        config.max_prompt_bytes = max_prompt_bytes;
        router(jobs, config).unwrap()
    }

    async fn get(router: Router, path: &str, api_key: Option<&str>) -> Response<Body> {
        let mut builder = Request::builder().uri(path);
        if let Some(api_key) = api_key {
            builder = builder.header(AUTHORIZATION, format!("Bearer {api_key}"));
        }
        router
            .oneshot(builder.body(Body::empty()).unwrap())
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn requires_bearer_auth_and_enforces_request_rate_limit() {
        let router = test_router(Arc::new(MockJobs::new(Vec::new())), 1, 2, 2, 1024);
        let unauthorized = get(router.clone(), "/jobs/99", None).await;
        assert_eq!(unauthorized.status(), StatusCode::UNAUTHORIZED);

        let first = get(
            router.clone(),
            "/jobs/99",
            Some("test-api-key-that-is-at-least-32-bytes"),
        )
        .await;
        assert_eq!(first.status(), StatusCode::NOT_FOUND);

        let healthy = get(router.clone(), "/health", None).await;
        assert_eq!(healthy.status(), StatusCode::OK);

        let limited = get(
            router,
            "/jobs/99",
            Some("test-api-key-that-is-at-least-32-bytes"),
        )
        .await;
        assert_eq!(limited.status(), StatusCode::TOO_MANY_REQUESTS);
    }

    #[tokio::test]
    async fn health_route_returns_ok_without_authentication() {
        let router = test_router(Arc::new(MockJobs::new(Vec::new())), 10, 2, 2, 1024);
        let response = get(router, "/health", None).await;

        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get(CONTENT_TYPE).unwrap(),
            "application/json"
        );
        let body = axum::body::to_bytes(response.into_body(), 1024)
            .await
            .unwrap();
        assert_eq!(body.as_ref(), br#"{"status":"ok"}"#);
    }

    #[tokio::test]
    async fn enforces_prompt_size_and_active_job_limits() {
        let jobs = Arc::new(MockJobs::new(Vec::new()));
        let router = test_router(Arc::clone(&jobs), 20, 1, 2, 3);
        let oversized = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/jobs")
                    .header(
                        AUTHORIZATION,
                        "Bearer test-api-key-that-is-at-least-32-bytes",
                    )
                    .header(CONTENT_TYPE, "application/json")
                    .body(Body::from(r#"{"prompt":"too long"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(oversized.status(), StatusCode::PAYLOAD_TOO_LARGE);

        let accepted = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/jobs")
                    .header(
                        AUTHORIZATION,
                        "Bearer test-api-key-that-is-at-least-32-bytes",
                    )
                    .header(CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"prompt":"ok","model":"selected-litellm-model"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(accepted.status(), StatusCode::CREATED);
        assert_eq!(
            jobs.submitted_models.lock().await.as_slice(),
            &[Some("selected-litellm-model".to_string())]
        );

        let full = router
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/jobs")
                    .header(
                        AUTHORIZATION,
                        "Bearer test-api-key-that-is-at-least-32-bytes",
                    )
                    .header(CONTENT_TYPE, "application/json")
                    .body(Body::from(r#"{"prompt":"ok"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(full.status(), StatusCode::TOO_MANY_REQUESTS);
    }

    #[tokio::test]
    async fn streams_persisted_job_events_over_sse() {
        let router = test_router(
            Arc::new(MockJobs::new(vec![job_record(7, JobStatus::Completed)])),
            20,
            2,
            2,
            1024,
        );
        let response = get(
            router,
            "/jobs/7/events",
            Some("test-api-key-that-is-at-least-32-bytes"),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let body = response.into_body().collect().await.unwrap().to_bytes();
        let body = String::from_utf8(body.to_vec()).unwrap();
        assert!(body.contains("event: job_event"));
        assert!(body.contains(r#""message":"queued""#));
    }

    #[tokio::test]
    async fn serves_registered_artifact_bytes() {
        let jobs = Arc::new(MockJobs::new(vec![job_record(7, JobStatus::Completed)]));
        jobs.artifacts.lock().await.insert(
            (7, "brief.json".to_string()),
            (
                JobArtifact {
                    name: "brief.json".to_string(),
                    relative_path: "7/brief.json".to_string(),
                    content_type: "application/json".to_string(),
                },
                br#"{"ok":true}"#.to_vec(),
            ),
        );
        let mut config = ServerConfig::new("test-api-key-that-is-at-least-32-bytes");
        config.requests_per_minute = 20;
        let router = router(jobs, config).unwrap();
        let response = get(
            router,
            "/jobs/7/artifacts/brief.json",
            Some("test-api-key-that-is-at-least-32-bytes"),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get(CONTENT_TYPE).unwrap(),
            "application/json"
        );
        assert_eq!(
            response.into_body().collect().await.unwrap().to_bytes(),
            br#"{"ok":true}"#.as_slice()
        );
    }

    #[tokio::test]
    async fn caps_concurrent_sse_streams() {
        let router = test_router(
            Arc::new(MockJobs::new(vec![
                job_record(1, JobStatus::Running),
                job_record(2, JobStatus::Running),
            ])),
            20,
            2,
            1,
            1024,
        );
        let first = get(
            router.clone(),
            "/jobs/1/events",
            Some("test-api-key-that-is-at-least-32-bytes"),
        )
        .await;
        assert_eq!(first.status(), StatusCode::OK);
        let second = get(
            router,
            "/jobs/2/events",
            Some("test-api-key-that-is-at-least-32-bytes"),
        )
        .await;
        assert_eq!(second.status(), StatusCode::TOO_MANY_REQUESTS);
        drop(first);
    }

    #[test]
    fn refuses_weak_api_keys() {
        let config = ServerConfig::new("too-short");
        assert!(router(Arc::new(MockJobs::new(Vec::new())), config).is_err());
    }
}
