use crate::render::{render_html, render_markdown};
use paper_models::{
    EvidenceClaim, Paper, PaperLink, PaperLinkRel, PaperReview, ResearchBrief, StudyType,
};
use paper_parsing::ParsedPaper;
use paper_review::ReviewReport;

/// Column headings used by both the Markdown and PDF renderers.
///
/// They match the fields of [`ReportRow`]: bibliographic identity, then the three reviewed
/// columns (kind of work, its conditions, main results), then the link.
pub const COLUMNS: [&str; 7] = [
    "Название",
    "Авторы",
    "Год",
    "Эксперимент/модель",
    "Условия",
    "Результаты",
    "Ссылка",
];

/// One table row: a reviewed paper joined with its bibliographic metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportRow {
    pub title: String,
    pub authors: String,
    pub year: String,
    /// Whether the work is experimental, model-based, or both.
    pub experiment: String,
    /// Conditions the experiment or model was run under.
    pub conditions: String,
    /// Main results of the work, one claim per line.
    pub results: String,
    pub link: String,
    pub link_label: String,
}

/// A rendered evidence-backed claim with its provenance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClaimView {
    pub statement: String,
    pub confidence: u8,
    pub papers: Vec<String>,
    pub uncertainty: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SynthesisSection {
    pub heading: &'static str,
    pub claims: Vec<ClaimView>,
}

/// Everything needed to render the report; built once, serialized many ways.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResearchReport {
    pub objective: String,
    pub generated_at: String,
    pub columns: [&'static str; 7],
    pub rows: Vec<ReportRow>,
    /// Short overall description of everything the review found.
    pub overview: String,
    pub synthesis: Vec<SynthesisSection>,
    pub uncertainties: Vec<String>,
    pub citations_total: usize,
    pub citations_unresolved: usize,
}

impl ResearchReport {
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }
}

/// Builds the report view model from a review report plus the parsed papers it
/// refers to. Reviews without matching metadata are skipped rather than guessed.
pub fn build_report(
    brief: &ResearchBrief,
    report: &ReviewReport,
    papers: &[ParsedPaper],
    generated_at: String,
) -> ResearchReport {
    let mut rows = Vec::with_capacity(report.reviews.len());
    for review in &report.reviews {
        let Some(parsed) = papers
            .iter()
            .find(|candidate| candidate.paper.id == review.paper_id)
        else {
            continue;
        };
        rows.push(build_row(review, parsed));
    }

    let synthesis = vec![
        section("Основные темы", &report.synthesis.themes),
        section("Согласие между работами", &report.synthesis.agreements),
        section("Расхождения", &report.synthesis.disagreements),
        section("Пробелы в покрытии", &report.synthesis.coverage_gaps),
    ]
    .into_iter()
    .filter(|entry| !entry.claims.is_empty())
    .collect();

    let citations_total = report.citations.len();
    let citations_unresolved = report
        .citations
        .iter()
        .filter(|citation| !matches!(citation.status, paper_models::CitationStatus::Matched))
        .count();

    let mut uncertainties = report.synthesis.uncertainties.clone();
    for review in &report.reviews {
        uncertainties.extend(review.uncertainties.iter().cloned());
    }
    uncertainties.extend(brief.uncertainties.iter().cloned());
    for failure in &report.failures {
        uncertainties.push(format!(
            "пропущено ({}): {}",
            failure.target, failure.message
        ));
    }
    dedup(&mut uncertainties);
    let reviewed_rows = rows.len();

    ResearchReport {
        objective: brief.objective.clone(),
        generated_at,
        columns: COLUMNS,
        rows,
        overview: build_overview(report, reviewed_rows),
        synthesis,
        uncertainties,
        citations_total,
        citations_unresolved,
    }
}

/// Short overall description of everything the review found.
///
/// The model writes it; when it does not, the counts of reviewed works and of each study kind
/// are stated instead, so the section never repeats titles and abstracts.
fn build_overview(report: &ReviewReport, rows: usize) -> String {
    let overview = clean(&report.synthesis.overview);
    if !overview.is_empty() {
        return overview;
    }
    if rows == 0 {
        return "Ни одна работа не получила проверенного обзора, обобщать нечего.".to_string();
    }
    let mut counts = [0usize; 5];
    for review in &report.reviews {
        let index = match review.study_type {
            StudyType::Experimental => 0,
            StudyType::ComputationalModel => 1,
            StudyType::MathematicalModel => 2,
            StudyType::Both => 3,
            StudyType::Unclear => 4,
        };
        counts[index] += 1;
    }
    let kinds = [
        (
            counts[0],
            "экспериментальная работа",
            "экспериментальных работ",
        ),
        (counts[1], "вычислительная модель", "вычислительных моделей"),
        (counts[2], "математическая модель", "математических моделей"),
        (
            counts[3],
            "работа «эксперимент и модель»",
            "работ «эксперимент и модель»",
        ),
        (
            counts[4],
            "работа без явно указанного типа",
            "работ без явно указанного типа",
        ),
    ];
    let listed = kinds
        .iter()
        .filter(|(count, _, _)| *count > 0)
        .map(|(count, one, many)| format!("{count} {}", plural(*count, one, many)))
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "Просмотрено {total_reviewed}: {listed}. По ним проверено {links} библиографических связей. Модель не сформулировала итоговый абзац, поэтому вывод собран из структурированных полей обзора.",
        total_reviewed = plural(rows, "одна работа", "работ"),
        links = report.citations.len(),
    )
}

/// Picks the Russian form that agrees with a numeral.
fn plural<'a>(count: usize, one: &'a str, many: &'a str) -> &'a str {
    if count % 10 == 1 && count % 100 != 11 {
        one
    } else {
        many
    }
}

/// Renders the Markdown/HTML/PDF trio for any already-built view model.
pub async fn render_artifacts(
    view: &ResearchReport,
    compiler: &crate::PdfCompiler,
) -> (crate::ReportArtifacts, Option<crate::ReportError>) {
    let markdown = render_markdown(view).into_bytes();
    let html_text = render_html(view);
    match compiler.compile(&html_text).await {
        Ok(pdf) => (
            crate::ReportArtifacts {
                markdown,
                html: html_text.into_bytes(),
                pdf: Some(pdf),
            },
            None,
        ),
        Err(error) => (
            crate::ReportArtifacts {
                markdown,
                html: html_text.into_bytes(),
                pdf: None,
            },
            Some(error),
        ),
    }
}

/// Builds one table row from a review plus the paper metadata it refers to.
///
/// The three content columns come straight from the structured review: the kind of study, the
/// conditions it was run under, and its main results. Nothing is guessed from section names, so
/// a dash means the article really did not state that.
fn build_row(review: &PaperReview, paper: &ParsedPaper) -> ReportRow {
    let (link, link_label) = best_link(&paper.paper);
    ReportRow {
        title: clean(&paper.paper.title),
        authors: format_authors(&paper.paper.authors),
        year: year_of(&paper.paper.published),
        experiment: study_type_cell(review),
        conditions: join_claims(&review.conditions),
        results: join_claims(&review.findings),
        link,
        link_label,
    }
}

/// The «Эксперимент/модель» cell: only the kind of work, plus caveats when it cannot be told.
/// Setups and parameters belong to «Условия», outcomes to «Результаты».
fn study_type_cell(review: &PaperReview) -> String {
    let mut lines = vec![review.study_type.label_ru().to_string()];
    if review.study_type == StudyType::Unclear {
        let caveats: Vec<String> = review
            .uncertainties
            .iter()
            .map(|text| clean(text))
            .filter(|text| !text.is_empty())
            .take(2)
            .collect();
        if !caveats.is_empty() {
            lines.push(format!("оговорки: {}", caveats.join("; ")));
        }
    }
    lines.join("\n")
}

fn section(heading: &'static str, claims: &[EvidenceClaim]) -> SynthesisSection {
    SynthesisSection {
        heading,
        claims: claims.iter().map(ClaimView::from_claim).collect(),
    }
}

impl ClaimView {
    fn from_claim(claim: &EvidenceClaim) -> Self {
        let mut papers: Vec<String> = claim
            .evidence
            .iter()
            .map(|evidence| clean(&evidence.paper_id))
            .filter(|id| !id.is_empty())
            .collect();
        dedup(&mut papers);
        ClaimView {
            statement: clean(&claim.statement),
            confidence: claim.confidence_percent,
            papers,
            uncertainty: claim
                .uncertainty
                .as_deref()
                .map(clean)
                .filter(|text| !text.is_empty()),
        }
    }
}

fn join_claims(claims: &[EvidenceClaim]) -> String {
    let items: Vec<String> = claims
        .iter()
        .map(|claim| clean(&claim.statement))
        .filter(|text| !text.is_empty())
        .collect();
    if items.is_empty() {
        return "—".to_string();
    }
    items.join("\n")
}

fn format_authors(authors: &[String]) -> String {
    let names: Vec<String> = authors.iter().map(|name| clean(name)).collect();
    let names: Vec<String> = names.into_iter().filter(|name| !name.is_empty()).collect();
    if names.is_empty() {
        return "—".to_string();
    }
    if names.len() > 6 {
        let mut shown = names[..6].join(", ");
        shown.push_str(&format!(" и ещё {}", names.len() - 6));
        return shown;
    }
    names.join(", ")
}

fn year_of(published: &str) -> String {
    let trimmed = published.trim();
    let candidate: String = trimmed
        .chars()
        .take_while(|ch| ch.is_ascii_digit())
        .collect();
    if candidate.len() == 4 {
        candidate
    } else if trimmed.is_empty() {
        "—".to_string()
    } else {
        clean(trimmed)
    }
}

/// Prefers a DOI URL, then a direct PDF link, then the abstract page.
fn best_link(paper: &Paper) -> (String, String) {
    if let Some(doi) = paper
        .doi
        .as_deref()
        .map(clean)
        .filter(|value| !value.is_empty())
    {
        let url = if doi.starts_with("http") {
            doi.clone()
        } else {
            format!("https://doi.org/{doi}")
        };
        return (url, doi);
    }
    if let Some(link) = pick_link(&paper.links, PaperLinkRel::Pdf) {
        return (link.href.clone(), link.href.clone());
    }
    if let Some(link) = pick_link(&paper.links, PaperLinkRel::Abstract) {
        return (link.href.clone(), link.href.clone());
    }
    if let Some(link) = paper
        .links
        .iter()
        .find(|link| link.href.trim().starts_with("http"))
    {
        return (link.href.clone(), link.href.clone());
    }
    ("—".to_string(), "—".to_string())
}

fn pick_link(links: &[PaperLink], rel: PaperLinkRel) -> Option<&PaperLink> {
    links
        .iter()
        .find(|link| link.rel == rel && link.href.trim().starts_with("http"))
}

fn clean(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn dedup(values: &mut Vec<String>) {
    let mut seen = std::collections::HashSet::new();
    values.retain(|value| seen.insert(value.clone()));
}
