use paper_finder::{MockPaperSearcher, Paper, PaperFinder, SearchQuery, SearchResults};

fn results() -> SearchResults {
    SearchResults {
        papers: vec![Paper {
            id: "paper-1".to_string(),
            title: "Test paper".to_string(),
            authors: vec!["A. Author".to_string()],
            summary: "Summary".to_string(),
            published: "2021".to_string(),
            doi: None,
            links: Vec::new(),
        }],
        total_results: 1,
        start: 0,
        items_per_page: 1,
    }
}

#[tokio::test]
async fn search_keeps_provider_results_and_failures_separate() {
    let finder = PaperFinder::new(vec![
        Box::new(MockPaperSearcher::new(results()).with_provider_name("first-provider")),
        Box::new(
            MockPaperSearcher::new(results())
                .with_provider_name("unavailable-provider")
                .with_failure("provider temporarily unavailable"),
        ),
    ]);

    let outcomes = finder.search(&SearchQuery::new("test")).await;

    assert_eq!(outcomes.len(), 2);
    assert_eq!(outcomes[0].provider, "first-provider");
    assert!(outcomes[0].result.is_ok());
    assert_eq!(outcomes[1].provider, "unavailable-provider");
    assert!(outcomes[1].result.is_err());
}
