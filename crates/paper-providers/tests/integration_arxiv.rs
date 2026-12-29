use paper_finder::{PaperLinkRel, PaperSearcher, SearchQuery};
use paper_providers::{ArxivClient, MockRequester};

const FEED: &str = include_str!("fixtures/arxiv_feed.xml");
// Live arXiv entries repeat `<link>` in two non-contiguous groups (abstract and
// pdf, then a doi link after summary/category/author elements).
const INTERLEAVED_FEED: &str = include_str!("fixtures/arxiv_feed_interleaved_links.xml");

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
async fn search_collects_interleaved_link_elements() {
    let requester = MockRequester::new(INTERLEAVED_FEED);
    let client = ArxivClient::with_requester(requester);
    let results = client
        .search(&SearchQuery::new("all:repro").max_results(1))
        .await
        .unwrap();

    assert_eq!(results.total_results, 42);
    assert_eq!(results.items_per_page, 1);
    let paper = &results.papers[0];
    assert_eq!(paper.authors, vec!["A. Author", "B. Author"]);
    assert_eq!(paper.doi.as_deref(), Some("10.1016/j.example.2024.100002"));
    // All three links survive, including the one after the non-link elements.
    assert_eq!(paper.links.len(), 3);
    assert_eq!(paper.links[0].rel, PaperLinkRel::Abstract);
    assert_eq!(paper.links[1].rel, PaperLinkRel::Pdf);
    assert_eq!(paper.links[2].rel, PaperLinkRel::Other);
    assert_eq!(
        paper.links[2].title.as_deref(),
        Some("doi"),
        "the trailing doi link must not be dropped"
    );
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
async fn plain_keyword_queries_require_every_term() {
    let requester = MockRequester::new(FEED);
    let client = ArxivClient::with_requester(requester.clone());
    client
        .search(&SearchQuery::new("ion implantation Ga2O3").max_results(5))
        .await
        .unwrap();

    let url = &requester.urls()[0];
    let search_query = url
        .query_pairs()
        .find(|(key, _)| key == "search_query")
        .unwrap()
        .1;
    // A bare query would be OR-expanded by arXiv; every term must be required.
    assert_eq!(
        search_query,
        "all:ion AND all:implantation AND all:Ga2O3"
    );
}

#[tokio::test]
async fn quoted_phrases_and_fielded_queries_are_preserved() {
    let requester = MockRequester::new(FEED);
    let client = ArxivClient::with_requester(requester.clone());
    client
        .search(&SearchQuery::new("\"ion implantation\" alpha-Ga2O3").max_results(5))
        .await
        .unwrap();
    client
        .search(&SearchQuery::new("cat:cond-mat.mtrl-sci AND all:Ga2O3").max_results(5))
        .await
        .unwrap();

    let urls = requester.urls();
    let query = |url: &url::Url| {
        url.query_pairs()
            .find(|(key, _)| key == "search_query")
            .unwrap()
            .1
            .to_string()
    };
    assert_eq!(
        query(&urls[0]),
        "all:\"ion implantation\" AND all:alpha-Ga2O3"
    );
    assert_eq!(query(&urls[1]), "cat:cond-mat.mtrl-sci AND all:Ga2O3");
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
