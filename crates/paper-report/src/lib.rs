//! Evidence-grounded research report rendering.
//!
//! The crate joins a `paper-review::ReviewReport` with the parsed `Paper`
//! metadata it refers to and renders the result as a Russian Markdown table,
//! a standalone HTML document, and (optionally) a PDF compiled with WeasyPrint.
//! PDF compilation is deliberately fallible: the Markdown/HTML artifacts always
//! exist so a missing compiler never loses the report.

mod compile;
mod error;
mod model;
mod render;

pub use compile::PdfCompiler;
pub use error::{ReportError, Result};
pub use model::{
    COLUMNS, ClaimView, METADATA_FALLBACK_NOTE, PaperNotes, ReportRow, ResearchReport,
    SynthesisSection, build_metadata_report, build_report, render_artifacts,
};
pub use render::{render_html, render_markdown};

use paper_models::ResearchBrief;
use paper_parsing::ParsedPaper;
use paper_review::ReviewReport;

/// The three report artifacts produced for a finished job.
#[derive(Debug, Clone)]
pub struct ReportArtifacts {
    pub markdown: Vec<u8>,
    pub html: Vec<u8>,
    pub pdf: Option<Vec<u8>>,
}

/// Convenience helper: build the evidence-backed view model and render it.
pub async fn build_artifacts(
    brief: &ResearchBrief,
    report: &ReviewReport,
    papers: &[ParsedPaper],
    compiler: &PdfCompiler,
) -> (ReportArtifacts, Option<ReportError>) {
    let view = build_report(brief, report, papers, timestamp());
    render_artifacts(&view, compiler).await
}

/// Current local time as an ISO-8601 timestamp with second precision.
pub fn timestamp() -> String {
    chrono::Local::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}
