use crate::model::{ClaimView, ResearchReport};

/// Renders the English Markdown table artifact (`review-report.md`).
pub fn render_markdown(report: &ResearchReport) -> String {
    let mut out = String::new();
    out.push_str("# Literature report\n\n");
    out.push_str(&format!("**Objective:** {}\n\n", inline(&report.objective)));
    if !report.generated_at.is_empty() {
        out.push_str(&format!(
            "**Generated at:** {}\n\n",
            inline(&report.generated_at)
        ));
    }
    out.push_str(&format!(
        "**Reviewed works in the table:** {} · **checked citations:** {} ({} unconfirmed)\n\n",
        report.rows.len(),
        report.citations_total,
        report.citations_unresolved
    ));

    if report.rows.is_empty() {
        out.push_str("_No verified review could be produced; the table is empty._\n");
        out.push_str("\n## Overall overview\n\n");
        out.push_str(&format!("{}\n", inline(&overview_text(report))));
        return out;
    }

    out.push_str("## Summary table\n\n");
    out.push_str("| ");
    out.push_str(&report.columns.join(" | "));
    out.push_str(" |\n|");
    for _ in report.columns {
        out.push_str(" --- |");
    }
    out.push('\n');
    for row in &report.rows {
        out.push_str("| ");
        out.push_str(&inline(&row.title));
        out.push_str(" | ");
        out.push_str(&inline(&row.authors));
        out.push_str(" | ");
        out.push_str(&inline(&row.year));
        out.push_str(" | ");
        out.push_str(&multiline(&row.experiment));
        out.push_str(" | ");
        out.push_str(&multiline(&row.conditions));
        out.push_str(" | ");
        out.push_str(&multiline(&row.results));
        out.push_str(" | ");
        if row.link == "—" {
            out.push('—');
        } else {
            out.push_str(&format!(
                "[{}]({})",
                inline(&row.link_label),
                angle(&row.link)
            ));
        }
        out.push_str(" |\n");
    }

    out.push_str("\n## Overall overview\n\n");
    out.push_str(&format!("{}\n\n", inline(&overview_text(report))));

    if !report.synthesis.is_empty() {
        out.push_str("## Synthesis\n\n");
        for section in &report.synthesis {
            out.push_str(&format!("### {}\n\n", section.heading));
            for claim in &section.claims {
                out.push_str(&format!(
                    "- {} ({}%){}\n",
                    inline(&claim.statement),
                    claim.confidence,
                    source_suffix(claim)
                ));
            }
            out.push('\n');
        }
    }

    if !report.uncertainties.is_empty() {
        out.push_str("## General uncertainties\n\n");
        for text in &report.uncertainties {
            out.push_str(&format!("- {}\n", inline(text)));
        }
        out.push('\n');
    }

    out.push_str("---\n\n");
    out.push_str(
        "Claims rely on quotes from the downloaded texts; percentages are the model's confidence.\n",
    );
    out
}

/// The overall description, with a stable fallback so the section is never blank.
fn overview_text(report: &ResearchReport) -> String {
    let overview = report.overview.trim();
    if overview.is_empty() {
        return format!(
            "The model did not formulate an overall conclusion; the table lists {} reviewed \
             works. The synthesis below describes the themes, agreements, and disagreements \
             between them.",
            report.rows.len()
        );
    }
    overview.to_string()
}

/// Renders a standalone HTML document with print CSS for WeasyPrint.
pub fn render_html(report: &ResearchReport) -> String {
    let mut out = String::new();
    out.push_str("<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n");
    out.push_str("<meta charset=\"utf-8\">\n");
    out.push_str("<title>Literature report</title>\n");
    out.push_str("<style>\n");
    out.push_str(STYLE);
    out.push_str("</style>\n</head>\n<body>\n");
    out.push_str("<h1>Literature report</h1>\n");
    out.push_str(&format!(
        "<p class=\"meta\"><b>Objective:</b> {}</p>\n",
        escape(&report.objective)
    ));
    if !report.generated_at.is_empty() {
        out.push_str(&format!(
            "<p class=\"meta\"><b>Generated at:</b> {}</p>\n",
            escape(&report.generated_at)
        ));
    }
    out.push_str(&format!(
        "<p class=\"meta\"><b>Reviewed works in the table:</b> {} · <b>checked citations:</b> {} \
         ({} unconfirmed)</p>\n",
        report.rows.len(),
        report.citations_total,
        report.citations_unresolved
    ));

    if report.rows.is_empty() {
        out.push_str(
            "<p class=\"empty\">No verified review could be produced; the table is empty.</p>\n",
        );
        out.push_str("<h2>Overall overview</h2>\n");
        out.push_str(&format!(
            "<p class=\"overview\">{}</p>\n",
            escape(&overview_text(report))
        ));
        out.push_str("</body>\n</html>\n");
        return out;
    }

    out.push_str("<h2>Summary table</h2>\n<table>\n");
    // Fixed widths: bibliographic columns stay narrow so Setup and Results get most of the page.
    out.push_str("<colgroup>");
    for width in COLUMN_WIDTHS {
        out.push_str(&format!("<col style=\"width: {width}%\">"));
    }
    out.push_str("</colgroup>\n<thead><tr>");
    for column in report.columns {
        out.push_str(&format!("<th>{}</th>", escape(column)));
    }
    out.push_str("</tr></thead>\n<tbody>\n");
    for row in &report.rows {
        out.push_str("<tr>");
        out.push_str(&format!("<td class=\"title\">{}</td>", escape(&row.title)));
        out.push_str(&format!("<td class=\"authors\">{}</td>", escape(&row.authors)));
        out.push_str(&format!("<td class=\"year\">{}</td>", escape(&row.year)));
        out.push_str(&format!("<td class=\"kind\">{}</td>", cell(&row.experiment)));
        out.push_str(&format!("<td>{}</td>", cell(&row.conditions)));
        out.push_str(&format!("<td>{}</td>", cell(&row.results)));
        out.push_str("<td class=\"link\">");
        if row.link == "—" {
            out.push('—');
        } else {
            out.push_str(&format!(
                "<a href=\"{}\">{}</a>",
                escape(&row.link),
                escape(&row.link_label)
            ));
        }
        out.push_str("</td></tr>\n");
    }
    out.push_str("</tbody>\n</table>\n");

    out.push_str("<h2>Overall overview</h2>\n");
    out.push_str(&format!(
        "<p class=\"overview\">{}</p>\n",
        escape(&overview_text(report))
    ));

    if !report.synthesis.is_empty() {
        out.push_str("<h2>Synthesis</h2>\n");
        for section in &report.synthesis {
            out.push_str(&format!("<h3>{}</h3>\n", escape(section.heading)));
            out.push_str("<ul>\n");
            for claim in &section.claims {
                out.push_str(&format!(
                    "<li>{} <span class=\"conf\">({}%)</span>{}</li>\n",
                    escape(&claim.statement),
                    claim.confidence,
                    html_source_suffix(claim)
                ));
            }
            out.push_str("</ul>\n");
        }
    }

    if !report.uncertainties.is_empty() {
        out.push_str("<h2>General uncertainties</h2>\n<ul>\n");
        for text in &report.uncertainties {
            out.push_str(&format!("<li>{}</li>\n", escape(text)));
        }
        out.push_str("</ul>\n");
    }

    out.push_str(
        "<p class=\"footnote\">Claims rely on quotes from the downloaded texts; percentages are \
         the model's confidence.</p>\n",
    );
    out.push_str("</body>\n</html>\n");
    out
}

/// Percentage widths of the seven table columns, in `COLUMNS` order: Title, Authors, Year,
/// Experiment/model, Setup, Results, Link. Setup and Results carry the reviewed content and
/// get most of the page; the bibliographic columns stay narrow.
const COLUMN_WIDTHS: [u8; 7] = [15, 9, 4, 8, 28, 28, 8];

const STYLE: &str = r#"
@page {
  size: A4 landscape;
  margin: 12mm;
  @bottom-right {
    content: counter(page) " / " counter(pages);
    font-size: 8pt;
    color: #666;
  }
}
:root { color-scheme: light; }
* { box-sizing: border-box; }
body {
  font-family: "DejaVu Sans", "Liberation Sans", "Noto Sans", "Arial Unicode MS", sans-serif;
  font-size: 9pt;
  line-height: 1.35;
  color: #1a1a1a;
}
h1 { font-size: 17pt; margin: 0 0 6pt; }
h2 { font-size: 12.5pt; margin: 14pt 0 6pt; }
h3 { font-size: 10.5pt; margin: 10pt 0 3pt; }
p.meta { margin: 2pt 0; }
table { width: 100%; border-collapse: collapse; table-layout: fixed; }
th, td {
  border: 0.5pt solid #b8b8b8;
  padding: 4pt 5pt;
  vertical-align: top;
  text-align: left;
  overflow-wrap: break-word;
  word-break: normal;
}
th { background: #eef1f6; font-weight: bold; }
tbody tr:nth-child(even) td { background: #fafbfc; }
td.title { font-weight: bold; }
td.authors { font-size: 8pt; }
td.year { text-align: center; white-space: nowrap; overflow-wrap: normal; }
td.kind { font-size: 8pt; }
td.link { font-size: 8pt; }
a { color: #1a4f9c; text-decoration: none; }
ul { margin: 0 0 8pt; padding-left: 14pt; }
li { margin-bottom: 3pt; }
.conf { color: #666; white-space: nowrap; }
.src { color: #666; font-size: 8pt; }
p.overview { margin: 0 0 8pt; }
.empty { font-style: italic; }
.footnote { color: #666; font-size: 8pt; margin-top: 12pt; }
"#;

/// Escapes a single line of Markdown table content.
fn inline(value: &str) -> String {
    value.replace('\\', "\\\\").replace('|', "\\|")
}

/// Keeps multi-line cell content readable by joining with `<br>`.
fn multiline(value: &str) -> String {
    value
        .lines()
        .map(|line| inline(line.trim()))
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("<br>")
}

fn angle(url: &str) -> String {
    format!("<{}>", url.replace('>', ""))
}

fn cell(value: &str) -> String {
    value
        .lines()
        .map(|line| escape(line.trim()))
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("<br>")
}

fn source_suffix(claim: &ClaimView) -> String {
    if claim.papers.is_empty() {
        return String::new();
    }
    let mut text = format!(" — sources: {}", claim.papers.join(", "));
    if let Some(uncertainty) = &claim.uncertainty {
        text.push_str(&format!("; uncertainty: {uncertainty}"));
    }
    text
}

fn html_source_suffix(claim: &ClaimView) -> String {
    if claim.papers.is_empty() && claim.uncertainty.is_none() {
        return String::new();
    }
    let mut parts = Vec::new();
    if !claim.papers.is_empty() {
        parts.push(format!("sources: {}", escape(&claim.papers.join(", "))));
    }
    if let Some(uncertainty) = &claim.uncertainty {
        parts.push(format!("uncertainty: {}", escape(uncertainty)));
    }
    format!(" <span class=\"src\">({})</span>", parts.join("; "))
}

fn escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(ch),
        }
    }
    out
}
