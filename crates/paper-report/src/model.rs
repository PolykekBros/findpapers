use crate::render::{render_html, render_markdown};
use paper_models::{EvidenceClaim, Paper, PaperLink, PaperLinkRel, PaperReview, ResearchBrief};
use paper_parsing::ParsedPaper;
use paper_review::ReviewReport;

/// Column headings used by both the Markdown and PDF renderers.
pub const COLUMNS: [&str; 7] = [
    "Название",
    "Авторы",
    "год",
    "Эксперимент/модель",
    "условия",
    "Результаты",
    "Ссылка",
];

/// One table row: a reviewed paper joined with its bibliographic metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportRow {
    pub title: String,
    pub authors: String,
    pub year: String,
    pub experiment: String,
    pub conditions: String,
    pub results: String,
    pub link: String,
    pub link_label: String,
}

/// Per-paper prose that does not fit the table (summary, limitations, caveats).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaperNotes {
    pub title: String,
    pub summary: String,
    pub limitations: Vec<String>,
    pub uncertainties: Vec<String>,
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
    pub notes: Vec<PaperNotes>,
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
    let mut notes = Vec::with_capacity(report.reviews.len());
    for review in &report.reviews {
        let Some(paper) = papers
            .iter()
            .map(|parsed| &parsed.paper)
            .find(|candidate| candidate.id == review.paper_id)
        else {
            continue;
        };
        rows.push(build_row(review, paper));
        notes.push(build_notes(review, paper));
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
    dedup(&mut uncertainties);

    ResearchReport {
        objective: brief.objective.clone(),
        generated_at,
        columns: COLUMNS,
        rows,
        notes,
        synthesis,
        uncertainties,
        citations_total,
        citations_unresolved,
    }
}

/// Builds a bibliographic-only report for jobs whose model review failed.
///
/// The evidence columns are intentionally empty so a reader can still see what
/// was found without mistaking placeholder text for a reviewed claim.
pub fn build_metadata_report(
    brief: &ResearchBrief,
    papers: &[ParsedPaper],
    generated_at: String,
) -> ResearchReport {
    let rows = papers
        .iter()
        .map(|parsed| {
            let (link, link_label) = best_link(&parsed.paper);
            ReportRow {
                title: clean(&parsed.paper.title),
                authors: format_authors(&parsed.paper.authors),
                year: year_of(&parsed.paper.published),
                experiment: "—".to_string(),
                conditions: "обзор не завершён".to_string(),
                results: "—".to_string(),
                link,
                link_label,
            }
        })
        .collect();
    ResearchReport {
        objective: brief.objective.clone(),
        generated_at,
        columns: COLUMNS,
        rows,
        notes: Vec::new(),
        synthesis: Vec::new(),
        uncertainties: brief.uncertainties.clone(),
        citations_total: 0,
        citations_unresolved: 0,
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

fn build_row(review: &PaperReview, paper: &Paper) -> ReportRow {
    let (link, link_label) = best_link(paper);
    ReportRow {
        title: clean(&paper.title),
        authors: format_authors(&paper.authors),
        year: year_of(&paper.published),
        experiment: join_claims(&review.methods),
        conditions: build_conditions(review, paper),
        results: join_claims(&review.findings),
        link,
        link_label,
    }
}

fn build_notes(review: &PaperReview, paper: &Paper) -> PaperNotes {
    PaperNotes {
        title: clean(&paper.title),
        summary: clean(&review.summary.statement),
        limitations: review
            .limitations
            .iter()
            .map(|claim| clean(&claim.statement))
            .collect(),
        uncertainties: review
            .uncertainties
            .iter()
            .map(|text| clean(text))
            .filter(|text| !text.is_empty())
            .collect(),
    }
}

fn build_conditions(review: &PaperReview, _paper: &Paper) -> String {
    let mut parts = Vec::new();
    let sections = evidence_sections(&review.methods);
    if !sections.is_empty() {
        parts.push(format!("разделы: {}", sections.join(", ")));
    }
    if let Some(confidence) = average_confidence(&review.methods) {
        parts.push(format!("уверенность {confidence}%"));
    }
    let caveats: Vec<String> = review
        .methods
        .iter()
        .filter_map(|claim| claim.uncertainty.as_deref())
        .map(clean)
        .filter(|text| !text.is_empty())
        .collect();
    if !caveats.is_empty() {
        parts.push(format!("оговорки: {}", caveats.join("; ")));
    }
    if parts.is_empty() {
        return "—".to_string();
    }
    parts.join(" · ")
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

fn evidence_sections(claims: &[EvidenceClaim]) -> Vec<String> {
    let mut sections: Vec<String> = claims
        .iter()
        .flat_map(|claim| claim.evidence.iter())
        .filter_map(|evidence| evidence.section.as_deref())
        .map(clean)
        .filter(|text| !text.is_empty())
        .collect();
    dedup(&mut sections);
    sections
}

fn average_confidence(claims: &[EvidenceClaim]) -> Option<u32> {
    if claims.is_empty() {
        return None;
    }
    let total: u32 = claims
        .iter()
        .map(|claim| u32::from(claim.confidence_percent))
        .sum();
    Some((total + claims.len() as u32 / 2) / claims.len() as u32)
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
