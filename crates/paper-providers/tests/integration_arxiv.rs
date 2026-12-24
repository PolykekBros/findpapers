use paper_finder::{PaperLinkRel, PaperSearcher, SearchQuery};
use paper_providers::{ArxivClient, MockRequester};

const FEED: &str = include_str!("fixtures/arxiv_feed.xml");

#[tokio::test]
async fn search_maps_fixture_to_shared_models() {
    let requester = MockRequester::new(FEED);
    let client = ArxivClient::with_requester(requester.clone());
    let results = client
        .search(&SearchQuery::new("cat:cs.AI").max_results(5))
        .await
        .unwrap();

    assert_eq!(results.total_results, 1);
    assert_eq!(results.papers.len(), 1);
    assert_eq!(results.papers[0].authors, vec!["A. Author"]);
    assert_eq!(results.papers[0].doi.as_deref(), Some("10.1000/test"));
    assert_eq!(results.papers[0].links[0].rel, PaperLinkRel::Pdf);
    assert_eq!(
        results.papers[0].links[0].content_type.as_deref(),
        Some("application/pdf")
    );
    assert_eq!(results.papers[0].links[0].title.as_deref(), Some("pdf"));
}

#[tokio::test]
async fn search_by_id_uses_id_list_parameter() {
    let requester = MockRequester::new(FEED);
    let client = ArxivClient::with_requester(requester.clone());
    client.search_by_id("2101.00001").await.unwrap();

    let url = &requester.urls()[0];
    assert_eq!(
        url.query_pairs()
            .find(|(key, _)| key == "id_list")
            .unwrap()
            .1,
        "2101.00001"
    );
    assert!(!url.query_pairs().any(|(key, _)| key == "search_query"));
}

#[tokio::test]
#[ignore = "live arXiv API test"]
async fn live_search() {
    let client = ArxivClient::new();
    let results = client
        .search(&SearchQuery::new("cat:cs.AI").max_results(5))
        .await
        .unwrap();
    assert!(!results.papers.is_empty());
}
