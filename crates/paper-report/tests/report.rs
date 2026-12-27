use paper_models::{
    CitationStatus, CitationVerification, Evidence, EvidenceClaim, LiteratureSynthesis, Paper,
    PaperLink, PaperLinkRel, PaperReview, ResearchBrief,
};
use paper_parsing::{PaperSection, ParsedPaper, Reference};
use paper_report::{
    COLUMNS, PdfCompiler, build_metadata_report, build_report, render_html, render_markdown,
};
use paper_review::ReviewReport;

fn claim(statement: &str, quote: &str, confidence: u8) -> EvidenceClaim {
    EvidenceClaim {
        statement: statement.to_string(),
        evidence: vec![Evidence {
            paper_id: "arxiv:1".to_string(),
            section: Some("Methods".to_string()),
            quote: quote.to_string(),
        }],
        confidence_percent: confidence,
        uncertainty: None,
    }
}

fn parsed_paper() -> ParsedPaper {
    ParsedPaper {
        paper: Paper {
            id: "arxiv:1".to_string(),
            title: "Graph   networks\nfor discovery".to_string(),
            authors: vec!["А. Иванов".to_string(), "B. Smith".to_string()],
            summary: "Abstract text".to_string(),
            published: "2024-03-11T00:00:00Z".to_string(),
            doi: Some("10.1234/abcd".to_string()),
            links: vec![
                PaperLink {
                    rel: PaperLinkRel::Abstract,
                    href: "https://arxiv.org/abs/1".to_string(),
                    content_type: None,
                    title: None,
                },
                PaperLink {
                    rel: PaperLinkRel::Pdf,
                    href: "https://arxiv.org/pdf/1".to_string(),
                    content_type: Some("application/pdf".to_string()),
                    title: None,
                },
            ],
        },
        text: "Methods body: Grounded quote.".to_string(),
        sections: vec![PaperSection {
            title: "Methods".to_string(),
            text: "Grounded quote.".to_string(),
        }],
        references: vec![Reference {
            label: "[1]".to_string(),
            text: "Someone. 2020.".to_string(),
        }],
    }
}

fn brief() -> ResearchBrief {
    ResearchBrief {
        objective: "Обзор методов поиска статей".to_string(),
        search_tasks: Vec::new(),
        inclusion_criteria: Vec::new(),
        exclusion_criteria: Vec::new(),
        uncertainties: vec!["Нет свежих работ по теме".to_string()],
    }
}

fn report() -> ReviewReport {
    ReviewReport {
        reviews: vec![PaperReview {
            paper_id: "arxiv:1".to_string(),
            summary: claim("Работа описывает графовую модель.", "Grounded quote.", 90),
            methods: vec![claim(
                "Эксперимент на корпусе 10k статей.",
                "Grounded quote.",
                80,
            )],
            findings: vec![
                claim("Точность выросла на 5%.", "Grounded quote.", 70),
                claim(
                    "Отмечена стабильность на шумных данных.",
                    "Grounded quote.",
                    60,
                ),
            ],
            limitations: vec![claim("Один датасет.", "Grounded quote.", 50)],
            uncertainties: vec!["Не хватает деталей предобработки".to_string()],
        }],
        synthesis: LiteratureSynthesis {
            themes: vec![claim("Тема: графовые модели.", "Grounded quote.", 75)],
            agreements: Vec::new(),
            disagreements: Vec::new(),
            coverage_gaps: Vec::new(),
            uncertainties: vec!["Мало источников".to_string()],
        },
        citations: vec![CitationVerification {
            source_paper_id: "arxiv:1".to_string(),
            reference_label: "[1]".to_string(),
            reference_text: "Someone. 2020.".to_string(),
            status: CitationStatus::Unmatched,
            matched_paper_id: None,
            candidate_paper_ids: Vec::new(),
            confidence_percent: 10,
            uncertainty: Some("Нет совпадений".to_string()),
        }],
        failures: Vec::new(),
    }
}

#[test]
fn markdown_table_uses_the_seven_required_columns() {
    let view = build_report(
        &brief(),
        &report(),
        &[parsed_paper()],
        "2026-01-01T00:00:00Z".into(),
    );
    let markdown = render_markdown(&view);

    assert_eq!(view.columns, COLUMNS);
    let header = markdown
        .lines()
        .find(|line| line.starts_with("| Название"))
        .expect("header row");
    for column in COLUMNS {
        assert!(header.contains(column), "missing column {column}");
    }
    assert!(markdown.contains("| [10.1234/abcd](<https://doi.org/10.1234/abcd>) |"));
    assert!(markdown.contains("Graph networks for discovery"));
    assert!(markdown.contains("А. Иванов, B. Smith"));
    assert!(markdown.contains("2024"));
    assert!(markdown.contains("Точность выросла на 5%.<br>Отмечена стабильность"));
    assert!(markdown.contains("разделы: Methods"));
    assert!(markdown.contains("Обзор методов поиска статей"));
}

#[test]
fn markdown_and_html_escape_cell_content() {
    let mut paper = parsed_paper();
    paper.paper.title = "Dangerous | <script>alert(1)</script>".to_string();
    let view = build_report(&brief(), &report(), &[paper], String::new());

    let markdown = render_markdown(&view);
    assert!(markdown.contains("Dangerous \\| <script>alert(1)</script>"));

    let html = render_html(&view);
    assert!(html.contains("Dangerous | &lt;script&gt;alert(1)&lt;/script&gt;"));
    assert!(!html.contains("<script>alert(1)</script>"));
}

#[test]
fn html_declares_a_complete_russian_document() {
    let view = build_report(
        &brief(),
        &report(),
        &[parsed_paper()],
        "2026-01-01T00:00:00Z".into(),
    );
    let html = render_html(&view);

    assert!(html.starts_with("<!DOCTYPE html>"));
    assert!(html.contains("<html lang=\"ru\">"));
    assert!(html.contains("<meta charset=\"utf-8\">"));
    assert!(html.contains("size: A4 landscape"));
    assert!(html.contains("<th>Эксперимент/модель</th>"));
    assert!(html.contains("<h2>Синтез</h2>"));
    assert!(html.contains("проверено ссылок:</b> 1 (1 не подтверждено)"));
    assert!(html.trim_end().ends_with("</html>"));
}

#[test]
fn reviews_without_metadata_are_skipped() {
    let view = build_report(&brief(), &report(), &[], String::new());
    assert!(view.is_empty());
    let markdown = render_markdown(&view);
    assert!(markdown.contains("таблица пуста"));
    assert!(render_html(&view).contains("class=\"empty\""));
}

#[tokio::test]
async fn disabled_compiler_reports_without_breaking_rendering() {
    let view = build_report(&brief(), &report(), &[parsed_paper()], String::new());
    let html = render_html(&view);
    let error = PdfCompiler::disabled()
        .compile(&html)
        .await
        .expect_err("disabled compiler must fail");
    assert!(matches!(error, paper_report::ReportError::Disabled));
}

#[tokio::test]
async fn real_weasyprint_compilation_when_available() {
    let compiler = PdfCompiler::new();
    let view = build_report(&brief(), &report(), &[parsed_paper()], String::new());
    let pdf = match compiler.compile(&render_html(&view)).await {
        Ok(pdf) => pdf,
        Err(error) => {
            // A machine without WeasyPrint must not fail the suite.
            assert!(!matches!(error, paper_report::ReportError::EmptyOutput));
            eprintln!("skipping PDF compilation: {error}");
            return;
        }
    };
    assert!(pdf.starts_with(b"%PDF"));
    assert!(pdf.len() > 1_000);
}

#[test]
fn environment_lookup_controls_the_compiler() {
    let disabled = PdfCompiler::from_lookup(|name| match name {
        "PAPERS_PDF_REPORT" => Some("false".to_string()),
        _ => None,
    });
    assert!(!disabled.is_enabled());

    let custom = PdfCompiler::from_lookup(|name| match name {
        "PAPERS_WEASYPRINT_BIN" => Some("  /usr/local/bin/wp ".to_string()),
        _ => None,
    });
    assert_eq!(custom.program(), "/usr/local/bin/wp");

    // Empty values (compose passthroughs) keep the defaults.
    let defaults = PdfCompiler::from_lookup(|name| match name {
        "PAPERS_PDF_REPORT" | "PAPERS_WEASYPRINT_BIN" => Some(String::new()),
        _ => None,
    });
    assert!(defaults.is_enabled());
    assert_eq!(defaults.program(), "weasyprint");
}

#[test]
fn metadata_fallback_fills_content_columns_from_the_parsed_text() {
    let view = build_metadata_report(&brief(), &[parsed_paper()], "2026-01-01T00:00:00Z".into());
    let markdown = render_markdown(&view);

    assert_eq!(view.rows.len(), 1);
    let row = &view.rows[0];
    // The Methods section is quoted into the experiment column instead of a dash.
    assert!(row.experiment.contains("Methods: Grounded quote."));
    // No Results section exists, so the abstract stands in.
    assert!(row.results.contains("Abstract text"));
    assert!(row.conditions.contains("год: 2024"));
    assert!(row.conditions.contains("DOI: 10.1234/abcd"));
    assert!(row.conditions.contains("источник: arxiv"));
    // The reader is told the columns are unverified excerpts.
    assert!(
        view.uncertainties
            .iter()
            .any(|entry| entry.contains("без проверки моделью"))
    );
    // Abstracts become per-paper notes so the overall picture is still readable.
    assert_eq!(view.notes.len(), 1);
    assert_eq!(view.notes[0].summary, "Abstract text");
    assert!(markdown.contains("Methods: Grounded quote."));
}

#[test]
fn reviewed_reports_fall_back_to_heuristics_only_for_empty_columns() {
    let mut partial = report();
    partial.reviews[0].methods.clear();
    partial.reviews[0].findings.clear();
    let view = build_report(
        &brief(),
        &partial,
        &[parsed_paper()],
        "2026-01-01T00:00:00Z".into(),
    );

    // Both content columns come from the parsed sections, not from dashes.
    assert!(view.rows[0].experiment.contains("Methods: Grounded quote."));
    assert!(view.rows[0].results.contains("Abstract text"));
    // The summary claim survives, so this is not treated as a full fallback.
    assert_eq!(view.notes[0].summary, "Работа описывает графовую модель.");
}

#[test]
fn heuristics_report_failures_and_keep_surviving_reviews() {
    let mut partial = report();
    partial.reviews.truncate(1);
    partial.failures.push(paper_review::ReviewFailure {
        target: "arxiv:9".to_string(),
        message: "agent backend: invalid structured model output".to_string(),
    });
    let view = build_report(
        &brief(),
        &partial,
        &[parsed_paper()],
        "2026-01-01T00:00:00Z".into(),
    );

    assert_eq!(view.rows.len(), 1);
    assert!(view.uncertainties.iter().any(
        |entry| entry.contains("arxiv:9") && entry.contains("invalid structured model output")
    ));
}
