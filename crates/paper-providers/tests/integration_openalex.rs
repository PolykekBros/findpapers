use paper_finder::{PaperLinkRel, PaperSearcher, SearchQuery, SortBy, SortOrder};
use paper_providers::{MockRequester, OpenAlexClient};

const FIXTURE: &str = include_str!("fixtures/openalex_works.json");

#[tokio::test]
async fn search_maps_openalex_fixture_to_shared_models() {
    let client = OpenAlexClient::with_requester_and_base_url(
        MockRequester::new(FIXTURE),
        "https://example.test/works",
    )
    .unwrap();
    let results = client
        .search(
            &SearchQuery::new("graph networks")
                .max_results(5)
                .start(12)
                .sort(SortBy::SubmittedDate, SortOrder::Ascending),
        )
        .await
        .unwrap();

    assert_eq!(results.total_results, 48);
    assert_eq!(results.start, 10);
    assert_eq!(results.items_per_page, 5);
    assert_eq!(results.papers.len(), 1);

    let paper = &results.papers[0];
    assert_eq!(paper.id, "https://openalex.org/W123456789");
    assert_eq!(paper.title, "A Study on Graphs Finds Patterns in Networks");
    assert_eq!(paper.authors, vec!["Grace Hopper"]);
    assert_eq!(paper.published, "2024-06-07");
    assert_eq!(paper.doi.as_deref(), Some("10.1234/openalex"));
    assert_eq!(
        paper.summary,
        "A Study on Graphs finds patterns in Networks"
    );
    assert!(paper.links.iter().any(|link| link.rel == PaperLinkRel::Pdf));
}

#[tokio::test]
async fn search_maps_offset_to_provider_page_and_sends_sort() {
    let requester = MockRequester::new(FIXTURE);
    let client = OpenAlexClient::with_requester_and_base_url(
        requester.clone(),
        "https://example.test/works",
    )
    .unwrap();
    client
        .search(
            &SearchQuery::new("networks")
                .max_results(5)
                .start(12)
                .sort(SortBy::SubmittedDate, SortOrder::Ascending),
        )
        .await
        .unwrap();

    let url = &requester.urls()[0];
    let pairs = url.query_pairs().collect::<Vec<_>>();
    assert!(pairs.contains(&(
        std::borrow::Cow::Borrowed("page"),
        std::borrow::Cow::Borrowed("3")
    )));
    assert!(pairs.contains(&(
        std::borrow::Cow::Borrowed("per_page"),
        std::borrow::Cow::Borrowed("5")
    )));
    assert!(pairs.contains(&(
        std::borrow::Cow::Borrowed("sort"),
        std::borrow::Cow::Borrowed("publication_date:asc")
    )));
}

#[tokio::test]
async fn search_reports_unsupported_updated_date_sort() {
    let requester = MockRequester::new(FIXTURE);
    let client = OpenAlexClient::with_requester_and_base_url(
        requester.clone(),
        "https://example.test/works",
    )
    .unwrap();

    let error = client
        .search(&SearchQuery::new("networks").sort(SortBy::LastUpdatedDate, SortOrder::Descending))
        .await
        .unwrap_err();

    assert!(error.to_string().contains("paid API plan"));
    assert!(requester.urls().is_empty());
}

#[tokio::test]
async fn search_rejects_offsets_past_basic_api_page_limit() {
    let requester = MockRequester::new(FIXTURE);
    let client = OpenAlexClient::with_requester_and_base_url(
        requester.clone(),
        "https://example.test/works",
    )
    .unwrap();

    let error = client
        .search(&SearchQuery::new("networks").max_results(100).start(10_000))
        .await
        .unwrap_err();

    assert!(error.to_string().contains("first 10,000 results"));
    assert!(requester.urls().is_empty());
}
