use paper_finder::{MockPaperSearcher, Paper, PaperSearcher, SearchQuery, SearchResults};

#[tokio::test]
async fn mock_paper_searcher_returns_fixed_results() {
    let paper = Paper {
        id: "test-id".to_string(),
        title: "Test paper".to_string(),
        authors: vec!["A. Author".to_string()],
        summary: "Summary".to_string(),
        published: "2021-01-01".to_string(),
        doi: None,
        links: Vec::new(),
    };
    let searcher = MockPaperSearcher::new(SearchResults {
        papers: vec![paper.clone()],
        total_results: 1,
        start: 0,
        items_per_page: 10,
    });
    let query = SearchQuery::new("test").max_results(5);

    let results = searcher.search(&query).await.unwrap();

    assert_eq!(results.papers, vec![paper]);
    assert_eq!(searcher.queries(), vec![query]);
}
