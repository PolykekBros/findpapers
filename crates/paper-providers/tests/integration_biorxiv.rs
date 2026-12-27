use paper_finder::{DateCutoff, PaperLinkRel, PaperSearcher, SearchQuery};
use paper_providers::{BioRxivClient, MockRequester};

const FIXTURE: &str = include_str!("fixtures/biorxiv_details.json");

#[tokio::test]
async fn search_matches_metadata_and_maps_shared_paper_fields() {
    let requester = MockRequester::new(FIXTURE);
    let client = BioRxivClient::with_requester_and_base_url(
        requester.clone(),
        "https://example.test/details/biorxiv",
    )
    .unwrap();
    let results = client
        .search(&SearchQuery::new("neural activity").max_results(5))
        .await
        .unwrap();

    assert_eq!(results.total_results, 2);
    assert_eq!(results.papers.len(), 2);
    let paper = &results.papers[0];
    assert_eq!(paper.id, "biorxiv:10.1101/2025.03.14.123456");
    assert_eq!(paper.title, "Neural activity during sleep");
    assert_eq!(paper.authors, vec!["Smith, J.", "Doe, A."]);
    assert_eq!(paper.published, "2025-03-15");
    assert_eq!(paper.doi.as_deref(), Some("10.1101/2025.03.14.123456"));
    assert_eq!(paper.summary, "We measure neural activity during sleep.");
    assert!(paper.links.iter().any(|link| {
        link.rel == PaperLinkRel::Pdf && link.href.ends_with("2025.03.14.123456.full.pdf")
    }));
    assert!(paper.links.iter().any(|link| link.rel == PaperLinkRel::Doi));
    assert_eq!(requester.urls().len(), 1);
}

#[tokio::test]
async fn search_uses_cutoff_and_walks_recent_pages_backwards() {
    let paginated_response = FIXTURE.replace("\"total\": \"3\"", "\"total\": \"61\"");
    let requester = MockRequester::new(paginated_response);
    let client = BioRxivClient::with_requester_and_base_url(
        requester.clone(),
        "https://example.test/details/biorxiv",
    )
    .unwrap();
    let results = client
        .search(
            &SearchQuery::new("not-present")
                .published_since(DateCutoff::new(2024, Some(3), Some(5)).unwrap()),
        )
        .await
        .unwrap();

    assert!(results.papers.is_empty());
    let urls = requester.urls();
    assert_eq!(urls.len(), 4);
    let first_segments = urls[0].path_segments().unwrap().collect::<Vec<_>>();
    assert_eq!(first_segments[2], "2024-03-05");
    let cursors = urls
        .iter()
        .skip(1)
        .map(|url| url.path_segments().unwrap().nth(4).unwrap().to_string())
        .collect::<Vec<_>>();
    assert_eq!(cursors, vec!["60", "30", "0"]);
}

#[tokio::test]
async fn search_surfaces_provider_api_errors() {
    let requester = MockRequester::new(
        r#"{"messages":[{"status":"Both dates must be in yyyy-mm-dd format"}],"collection":[]}"#,
    );
    let client = BioRxivClient::with_requester_and_base_url(
        requester,
        "https://example.test/details/biorxiv",
    )
    .unwrap();

    let error = client
        .search(&SearchQuery::new("neural"))
        .await
        .unwrap_err();

    assert!(
        error
            .to_string()
            .contains("Both dates must be in yyyy-mm-dd format")
    );
}
