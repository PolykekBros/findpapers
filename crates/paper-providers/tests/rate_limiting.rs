use paper_providers::{MockRequester, RateLimitedRequester, Requester};
use std::time::Duration;
use url::Url;

#[tokio::test]
async fn concurrent_requests_respect_the_configured_minimum_interval() {
    let mock = MockRequester::new("{}");
    let requester = RateLimitedRequester::new(mock.clone(), Duration::from_millis(30));
    let url = Url::parse("https://example.test/").unwrap();

    let (first, second) = tokio::join!(requester.get(&url), requester.get(&url));
    first.unwrap();
    second.unwrap();

    let times = mock.request_times();
    assert_eq!(times.len(), 2);
    assert!(times[1].duration_since(times[0]) >= Duration::from_millis(20));
}
