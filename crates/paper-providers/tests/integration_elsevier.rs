use paper_finder::Error;
use paper_providers::{ElsevierClient, MockRequester, RequestFuture, Requester};
use url::Url;

const FIXTURE: &str = include_str!("fixtures/elsevier_fulltext.xml");

#[tokio::test]
async fn requests_full_xml_view_with_credentials() {
    let requester = MockRequester::new(FIXTURE);
    let client = ElsevierClient::with_requester(
        requester.clone(),
        "test-key",
        Some("institution-token".to_string()),
    );
    let xml = client
        .fulltext_xml("10.1016/j.example.2024.01.001")
        .await
        .unwrap()
        .expect("full text");
    assert!(xml.contains("<full-text-retrieval-response"));

    let url = &requester.urls()[0];
    assert_eq!(
        url.path(),
        "/content/article/doi/10.1016/j.example.2024.01.001"
    );
    let pairs = url.query_pairs().collect::<Vec<_>>();
    assert!(pairs.iter().any(|(k, v)| k == "apiKey" && v == "test-key"));
    assert!(pairs.iter().any(|(k, v)| k == "httpAccept" && v == "text/xml"));
    assert!(pairs.iter().any(|(k, v)| k == "view" && v == "FULL"));
    assert!(
        pairs
            .iter()
            .any(|(k, v)| k == "insttoken" && v == "institution-token")
    );
}

struct NotFoundRequester;

impl Requester for NotFoundRequester {
    fn get<'a>(&'a self, _url: &'a Url) -> RequestFuture<'a, String> {
        Box::pin(async { Err(Error::Api("HTTP error: 404 Not Found".to_string())) })
    }
}

#[tokio::test]
async fn unentitled_articles_report_no_copy_but_other_errors_surface() {
    let client = ElsevierClient::with_requester(NotFoundRequester, "test-key", None);
    assert_eq!(client.fulltext_xml("10.1016/j.closed").await.unwrap(), None);

    let client = ElsevierClient::with_requester(
        MockRequester::new(r#"{"service-error": {"status": "quota exceeded"}}"#),
        "test-key",
        None,
    );
    assert!(client.fulltext_xml("10.1016/j.example").await.is_err());
}
