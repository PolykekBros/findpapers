use paper_finder::{PaperLinkRel, PaperSearcher, SearchQuery};
use paper_providers::{MockRequester, SemanticScholarClient};

const FIXTURE: &str = include_str!("fixtures/semantic_scholar_search.json");

#[tokio::test]
async fn search_maps_semantic_scholar_fixture_to_shared_models() {
    let client = SemanticScholarClient::with_requester_and_base_url(
        MockRequester::new(FIXTURE),
        "https://example.test/graph/v1/paper/search",
    )
    .unwrap();
    let results = client
        .search(&SearchQuery::new("graph networks").max_results(5).start(20))
        .await
        .unwrap();

    assert_eq!(results.total_results, 23);
    assert_eq!(results.start, 20);
    assert_eq!(results.items_per_page, 5);
    assert_eq!(results.papers.len(), 1);

    let paper = &results.papers[0];
    assert_eq!(paper.id, "semanticscholar:s2-paper-1");
    assert_eq!(paper.title, "A Semantic Scholar Test Paper");
    assert_eq!(paper.authors, vec!["Ada Lovelace"]);
    assert_eq!(paper.published, "2024");
    assert_eq!(paper.doi.as_deref(), Some("10.1234/semanticscholar"));
    assert!(paper.links.iter().any(|link| link.rel == PaperLinkRel::Pdf));
}

#[tokio::test]
async fn search_sends_pagination_and_requested_fields() {
    let requester = MockRequester::new(FIXTURE);
    let client = SemanticScholarClient::with_requester_and_base_url(
        requester.clone(),
        "https://example.test/graph/v1/paper/search",
    )
    .unwrap();
    client
        .search(&SearchQuery::new("networks").max_results(500).start(40))
        .await
        .unwrap();

    let url = &requester.urls()[0];
    let pairs = url.query_pairs().collect::<Vec<_>>();
    assert!(pairs.contains(&(
        std::borrow::Cow::Borrowed("limit"),
        std::borrow::Cow::Borrowed("100")
    )));
    assert!(pairs.contains(&(
        std::borrow::Cow::Borrowed("offset"),
        std::borrow::Cow::Borrowed("40")
    )));
    assert!(pairs.iter().any(|(key, value)| {
        key == "fields" && value.contains("paperId") && value.contains("openAccessPdf")
    }));
}
