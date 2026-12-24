use paper_finder::{
    DateCutoff, MockPaperSearcher, Paper, PaperFinder, PaperLink, SearchQuery, SearchResults,
};

fn paper(id: &str, title: &str, published: &str, doi: Option<&str>, summary: &str) -> Paper {
    Paper {
        id: id.to_string(),
        title: title.to_string(),
        authors: Vec::new(),
        summary: summary.to_string(),
        published: published.to_string(),
        doi: doi.map(str::to_string),
        links: Vec::<PaperLink>::new(),
    }
}

fn results(papers: Vec<Paper>) -> SearchResults {
    SearchResults {
        total_results: papers.len(),
        items_per_page: papers.len(),
        papers,
        start: 0,
    }
}

#[tokio::test]
async fn ranked_search_filters_deduplicates_and_keeps_provider_errors() {
    let finder = PaperFinder::new(vec![
        Box::new(
            MockPaperSearcher::new(results(vec![
                paper(
                    "arxiv:1",
                    "Graph Neural Networks",
                    "2022-04-03",
                    Some("https://doi.org/10.1234/duplicate"),
                    "A useful paper.",
                ),
                paper(
                    "title-copy",
                    "Graph Neural Networks",
                    "2022",
                    None,
                    "Duplicate record.",
                ),
                paper(
                    "old",
                    "Graph Methods",
                    "2020-05-01",
                    None,
                    "Before the date cutoff.",
                ),
                paper(
                    "undated",
                    "Graph Neural Models",
                    "",
                    None,
                    "Publication date is unknown.",
                ),
            ]))
            .with_provider_name("first"),
        ),
        Box::new(
            MockPaperSearcher::new(results(vec![
                paper(
                    "crossref:1",
                    "Graph Neural Networks",
                    "2022-04-03",
                    Some("10.1234/duplicate"),
                    "Same DOI.",
                ),
                paper(
                    "graph-only",
                    "Graph Models",
                    "2023",
                    None,
                    "A neural approach to graphs.",
                ),
            ]))
            .with_provider_name("second"),
        ),
        Box::new(
            MockPaperSearcher::new(results(Vec::new()))
                .with_provider_name("unavailable")
                .with_failure("temporarily unavailable"),
        ),
    ]);

    let ranked = finder
        .search_ranked(
            &SearchQuery::new("graph neural")
                .published_since(DateCutoff::new(2021, Some(6), Some(1)).unwrap()),
        )
        .await;

    assert_eq!(ranked.results.total_results, 2);
    assert_eq!(ranked.results.papers[0].title, "Graph Neural Networks");
    assert_eq!(ranked.results.papers[0].id, "arxiv:1");
    assert_eq!(ranked.results.papers[1].id, "graph-only");
    assert_eq!(ranked.provider_errors.len(), 1);
    assert_eq!(ranked.provider_errors[0].provider, "unavailable");
    assert!(
        ranked.provider_errors[0]
            .message
            .contains("temporarily unavailable")
    );
}

#[test]
fn date_cutoffs_validate_calendar_dates() {
    assert!(DateCutoff::new(0, None, None).is_none());
    assert!(DateCutoff::new(2023, Some(2), Some(29)).is_none());
    assert!(DateCutoff::new(2024, Some(2), Some(29)).is_some());
    assert!(DateCutoff::new(2024, None, Some(1)).is_none());
}

#[tokio::test]
async fn distinct_dois_with_same_title_and_year_are_not_deduplicated() {
    let finder = PaperFinder::new(vec![Box::new(MockPaperSearcher::new(results(vec![
        paper(
            "paper-one",
            "Graph Neural Networks for Scientific Discovery",
            "2024",
            Some("10.1234/one"),
            "",
        ),
        paper(
            "paper-two",
            "Graph Neural Networks for Scientific Discovery",
            "2024",
            Some("10.1234/two"),
            "",
        ),
    ])))]);

    let ranked = finder
        .search_ranked(&SearchQuery::new("graph neural"))
        .await;

    assert_eq!(ranked.results.papers.len(), 2);
}

#[tokio::test]
async fn stable_provider_ids_are_deduplicated_without_doi() {
    let finder = PaperFinder::new(vec![Box::new(MockPaperSearcher::new(results(vec![
        paper(
            "semanticscholar:stable-id",
            "Graph Neural Networks",
            "2024",
            None,
            "",
        ),
        paper(
            "semanticscholar:stable-id",
            "A different record title",
            "2023",
            None,
            "",
        ),
    ])))]);

    let ranked = finder
        .search_ranked(&SearchQuery::new("graph neural"))
        .await;

    assert_eq!(ranked.results.papers.len(), 1);
}

#[tokio::test]
async fn publication_cutoff_is_inclusive_and_excludes_unknown_dates() {
    let finder = PaperFinder::new(vec![Box::new(MockPaperSearcher::new(results(vec![
        paper("boundary", "Publication on cutoff", "2021-06-01", None, ""),
        paper(
            "before",
            "Publication before cutoff",
            "2021-05-31",
            None,
            "",
        ),
        paper("unknown", "Publication date unknown", "", None, ""),
    ])))]);

    let ranked = finder
        .search_ranked(
            &SearchQuery::new("").published_since(DateCutoff::new(2021, Some(6), Some(1)).unwrap()),
        )
        .await;

    assert_eq!(ranked.results.papers.len(), 1);
    assert_eq!(ranked.results.papers[0].id, "boundary");
}
