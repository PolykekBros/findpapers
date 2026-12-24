use paper_finder::{PaperLinkRel, PaperSearcher, SearchQuery, SortBy, SortOrder};
use paper_providers::{CrossrefClient, MockRequester};

const FIXTURE: &str = include_str!("fixtures/crossref_works.json");

#[tokio::test]
async fn search_maps_crossref_fixture_to_shared_models() {
    let requester = MockRequester::new(FIXTURE);
    let client = CrossrefClient::with_requester(requester);
    let results = client
        .search(
            &SearchQuery::new("distributed systems")
                .max_results(5)
                .start(10)
                .sort(SortBy::SubmittedDate, SortOrder::Ascending),
        )
        .await
        .unwrap();

    assert_eq!(results.total_results, 42);
    assert_eq!(results.start, 10);
    assert_eq!(results.items_per_page, 5);
    assert_eq!(results.papers.len(), 1);

    let paper = &results.papers[0];
    assert_eq!(paper.id, "10.1234/test");
    assert_eq!(paper.title, "A Crossref Test Paper");
    assert_eq!(paper.authors, vec!["Ada Lovelace"]);
    assert_eq!(paper.published, "2024-03-15");
    assert_eq!(paper.doi.as_deref(), Some("10.1234/test"));
    assert!(paper.links.iter().any(|link| link.rel == PaperLinkRel::Pdf));
}

#[tokio::test]
async fn search_sets_crossref_query_parameters() {
    let requester = MockRequester::new(FIXTURE);
    let client = CrossrefClient::with_requester(requester.clone());
    client
        .search(
            &SearchQuery::new("machine learning")
                .max_results(7)
                .start(3)
                .sort(SortBy::LastUpdatedDate, SortOrder::Ascending),
        )
        .await
        .unwrap();

    let url = &requester.urls()[0];
    let pairs = url.query_pairs().collect::<Vec<_>>();
    assert!(pairs.contains(&(
        std::borrow::Cow::Borrowed("query"),
        std::borrow::Cow::Borrowed("machine learning")
    )));
    assert!(pairs.contains(&(
        std::borrow::Cow::Borrowed("rows"),
        std::borrow::Cow::Borrowed("7")
    )));
    assert!(pairs.contains(&(
        std::borrow::Cow::Borrowed("offset"),
        std::borrow::Cow::Borrowed("3")
    )));
    assert!(pairs.contains(&(
        std::borrow::Cow::Borrowed("sort"),
        std::borrow::Cow::Borrowed("updated")
    )));
    assert!(pairs.contains(&(
        std::borrow::Cow::Borrowed("order"),
        std::borrow::Cow::Borrowed("asc")
    )));
}

#[tokio::test]
#[ignore = "live Crossref API test"]
async fn live_crossref_search() {
    let client = CrossrefClient::new();
    let results = client
        .search(&SearchQuery::new("distributed systems").max_results(5))
        .await
        .unwrap();
    assert!(!results.papers.is_empty());
}
