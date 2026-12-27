use axum::{
    Router,
    extract::State,
    http::{HeaderMap, StatusCode},
    routing::get,
};
use paper_providers::{Requester, ReqwestRequester};
use std::sync::{Arc, Mutex};
use tokio::net::TcpListener;
use url::Url;

#[derive(Clone, Default)]
struct ServerState {
    hits: Arc<Mutex<usize>>,
    /// Status codes returned per request; the last entry repeats once exhausted.
    statuses: Vec<u16>,
    retry_after: Option<&'static str>,
}

fn router(state: ServerState) -> Router {
    Router::new().route("/", get(respond)).with_state(state)
}

async fn respond(State(state): State<ServerState>) -> (StatusCode, HeaderMap) {
    let hit = {
        let mut hits = state.hits.lock().unwrap();
        *hits += 1;
        *hits
    };
    let index = (hit - 1).min(state.statuses.len().saturating_sub(1));
    let status = StatusCode::from_u16(state.statuses[index]).unwrap();
    let mut response_headers = HeaderMap::new();
    if let Some(value) = state.retry_after {
        response_headers.insert(axum::http::header::RETRY_AFTER, value.parse().unwrap());
    }
    (status, response_headers)
}

async fn spawn(state: ServerState) -> Url {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, router(state)).await.unwrap();
    });
    Url::parse(&format!("http://{address}/")).unwrap()
}

#[tokio::test]
async fn retries_429_and_returns_the_eventual_success() {
    let hits = Arc::new(Mutex::new(0usize));
    let state = ServerState {
        hits: Arc::clone(&hits),
        statuses: vec![429, 200],
        retry_after: None,
    };
    let url = spawn(state).await;
    // Zero retries disabled would fail; here one retry must succeed.
    let requester = ReqwestRequester::new().with_max_retries(1);

    let body = requester.get(&url).await;

    assert!(body.is_ok(), "expected success after retry: {body:?}");
    assert_eq!(*hits.lock().unwrap(), 2);
}

#[tokio::test]
async fn honors_retry_after_hint_before_retrying() {
    let hits = Arc::new(Mutex::new(0usize));
    let state = ServerState {
        hits: Arc::clone(&hits),
        statuses: vec![429, 200],
        retry_after: Some("1"),
    };
    let url = spawn(state).await;
    let requester = ReqwestRequester::new().with_max_retries(1);

    let started = std::time::Instant::now();
    requester.get(&url).await.unwrap();
    let elapsed = started.elapsed();

    assert_eq!(*hits.lock().unwrap(), 2);
    // The hint asks for one second; backoff-1s would also pass, so assert the
    // retry did not happen instantly.
    assert!(
        elapsed >= std::time::Duration::from_millis(900),
        "{elapsed:?}"
    );
}

#[tokio::test]
async fn stops_after_max_retries_and_reports_the_api_error() {
    let hits = Arc::new(Mutex::new(0usize));
    let state = ServerState {
        hits: Arc::clone(&hits),
        statuses: vec![429],
        retry_after: Some("0"),
    };
    let url = spawn(state).await;
    let requester = ReqwestRequester::new().with_max_retries(2);

    let error = requester.get(&url).await.unwrap_err();

    assert!(
        matches!(&error, paper_finder::Error::Api(message) if message.contains("429")),
        "{error}"
    );
    // Initial attempt plus two retries.
    assert_eq!(*hits.lock().unwrap(), 3);
}

#[tokio::test]
async fn permanent_errors_are_not_retried() {
    let hits = Arc::new(Mutex::new(0usize));
    let state = ServerState {
        hits: Arc::clone(&hits),
        statuses: vec![404],
        retry_after: None,
    };
    let url = spawn(state).await;

    let error = ReqwestRequester::new().get(&url).await.unwrap_err();

    assert!(matches!(error, paper_finder::Error::Api(_)), "{error}");
    assert_eq!(*hits.lock().unwrap(), 1);
}

#[tokio::test]
async fn zero_max_retries_restores_single_attempt_behavior() {
    let hits = Arc::new(Mutex::new(0usize));
    let state = ServerState {
        hits: Arc::clone(&hits),
        statuses: vec![503],
        retry_after: None,
    };
    let url = spawn(state).await;
    let requester = ReqwestRequester::new().with_max_retries(0);

    let error = requester.get(&url).await.unwrap_err();

    assert!(matches!(error, paper_finder::Error::Api(_)), "{error}");
    assert_eq!(*hits.lock().unwrap(), 1);
}

/// Short, explicit timings so the cooldown assertions stay fast.
fn fast_config() -> paper_providers::RequestConfig {
    paper_providers::RequestConfig {
        timeout: std::time::Duration::from_secs(5),
        max_retries: 1,
        initial_backoff: std::time::Duration::from_millis(1),
        max_retry_delay: std::time::Duration::from_millis(10),
        cooldown: std::time::Duration::from_millis(300),
        max_cooldown: std::time::Duration::from_secs(1),
    }
}

#[tokio::test]
async fn terminal_429_parks_the_provider_for_the_cooldown() {
    let hits = Arc::new(Mutex::new(0usize));
    let state = ServerState {
        hits: Arc::clone(&hits),
        statuses: vec![429],
        retry_after: None,
    };
    let url = spawn(state).await;
    let requester =
        paper_providers::default_requester(std::time::Duration::from_millis(1), &fast_config());

    requester.get(&url).await.unwrap_err();
    let first_hits = *hits.lock().unwrap();
    assert_eq!(first_hits, 2, "initial attempt plus one retry");

    let started = std::time::Instant::now();
    requester.get(&url).await.unwrap_err();
    let elapsed = started.elapsed();

    assert!(
        elapsed >= std::time::Duration::from_millis(250),
        "the provider should stay parked after a 429, waited {elapsed:?}"
    );
    assert_eq!(*hits.lock().unwrap(), first_hits + 2);
}

#[tokio::test]
async fn a_longer_retry_after_hint_extends_the_cooldown() {
    let hits = Arc::new(Mutex::new(0usize));
    let state = ServerState {
        hits: Arc::clone(&hits),
        statuses: vec![429],
        retry_after: Some("1"),
    };
    let url = spawn(state).await;
    let requester =
        paper_providers::default_requester(std::time::Duration::from_millis(1), &fast_config());

    requester.get(&url).await.unwrap_err();
    let hits_after_first = *hits.lock().unwrap();

    let started = std::time::Instant::now();
    requester.get(&url).await.unwrap_err();

    assert!(
        started.elapsed() >= std::time::Duration::from_millis(900),
        "Retry-After: 1 should outlast the 300ms cooldown floor, waited {:?}",
        started.elapsed()
    );
    assert_eq!(*hits.lock().unwrap(), hits_after_first + 2);
}

#[tokio::test]
async fn a_recovered_provider_is_not_parked() {
    let hits = Arc::new(Mutex::new(0usize));
    let state = ServerState {
        hits: Arc::clone(&hits),
        statuses: vec![429, 200],
        retry_after: None,
    };
    let url = spawn(state).await;
    let requester =
        paper_providers::default_requester(std::time::Duration::from_millis(1), &fast_config());

    requester.get(&url).await.unwrap();

    // A retry that succeeds leaves the provider usable straight away.
    let started = std::time::Instant::now();
    requester.get(&url).await.unwrap();
    assert!(started.elapsed() < std::time::Duration::from_millis(250));
}
