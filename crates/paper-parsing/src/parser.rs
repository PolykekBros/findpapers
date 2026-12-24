use crate::{Error, Result};
use paper_models::Paper;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaperSection {
    pub title: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reference {
    pub label: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedPaper {
    pub paper: Paper,
    pub text: String,
    pub sections: Vec<PaperSection>,
    pub references: Vec<Reference>,
}

pub trait PaperParser {
    fn parse(&self, paper: Paper, pdf: &[u8]) -> Result<ParsedPaper>;
}

#[derive(Debug, Clone)]
pub struct PdfParser {
    min_text_length: usize,
}

impl Default for PdfParser {
    fn default() -> Self {
        Self::new()
    }
}

impl PdfParser {
    pub fn new() -> Self {
        Self { min_text_length: 1 }
    }

    pub fn with_min_text_length(min_text_length: usize) -> Self {
        Self { min_text_length }
    }
}

impl PaperParser for PdfParser {
    fn parse(&self, paper: Paper, pdf: &[u8]) -> Result<ParsedPaper> {
        let text = pdf_extract::extract_text_from_mem(pdf)
            .map_err(|error| Error::Parse(error.to_string()))?;
        let text = text.trim().to_string();
        if text.is_empty() || text.chars().count() < self.min_text_length {
            return Err(Error::NoText);
        }

        let sections = extract_sections(&text);
        let references = extract_references(&sections);

        Ok(ParsedPaper {
            paper,
            text,
            sections,
            references,
        })
    }
}

fn extract_sections(text: &str) -> Vec<PaperSection> {
    let mut sections = Vec::new();
    let mut current: Option<PaperSection> = None;
    let text = split_embedded_headings(text);

    for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
        if let Some(title) = recognized_heading(line) {
            if let Some(section) = current.take() {
                sections.push(section);
            }
            current = Some(PaperSection {
                title: title.to_string(),
                text: String::new(),
            });
        } else if let Some(section) = current.as_mut() {
            append_line(&mut section.text, line);
        } else {
            current = Some(PaperSection {
                title: "Front Matter".to_string(),
                text: line.to_string(),
            });
        }
    }

    if let Some(section) = current {
        sections.push(section);
    }
    sections
}

fn split_embedded_headings(text: &str) -> String {
    const HEADINGS: &[&str] = &[
        "Abstract",
        "Introduction",
        "Background",
        "Related Work",
        "Methods",
        "Method",
        "Methodology",
        "Materials and Methods",
        "Results",
        "Experiments",
        "Experimental Results",
        "Discussion",
        "Limitations",
        "Conclusion",
        "Conclusions",
        "References",
        "Bibliography",
        "Acknowledgments",
        "Acknowledgements",
    ];

    let mut breaks = Vec::new();
    for heading in HEADINGS {
        for (index, _) in text.match_indices(heading) {
            let mut start = index;
            let bytes = text.as_bytes();
            let mut digit_start = index;
            if digit_start > 0 && bytes[digit_start - 1] == b' ' {
                digit_start -= 1;
                let digit_end = digit_start;
                while digit_start > 0 && bytes[digit_start - 1].is_ascii_digit() {
                    digit_start -= 1;
                }
                if digit_start < digit_end
                    && (digit_start == 0 || !bytes[digit_start - 1].is_ascii_alphanumeric())
                {
                    start = digit_start;
                }
            }
            if start > 0 && !bytes[start - 1].is_ascii_whitespace() {
                breaks.push(start);
            }
            let end = index + heading.len();
            if end < text.len() && bytes[end] != b'\n' {
                breaks.push(end);
            }
        }
    }
    let bytes = text.as_bytes();
    for (index, byte) in bytes.iter().enumerate() {
        if *byte != b'[' || index + 2 >= bytes.len() || !bytes[index + 1].is_ascii_digit() {
            continue;
        }
        let mut close = index + 2;
        while close < bytes.len() && bytes[close].is_ascii_digit() {
            close += 1;
        }
        if close < bytes.len() && bytes[close] == b']' && index > 0 {
            breaks.push(index);
        }
    }

    breaks.sort_unstable();
    breaks.dedup();
    let mut normalized = String::with_capacity(text.len() + breaks.len());
    let mut last = 0;
    for index in breaks {
        normalized.push_str(&text[last..index]);
        normalized.push('\n');
        last = index;
    }
    normalized.push_str(&text[last..]);
    normalized
}

fn recognized_heading(line: &str) -> Option<&'static str> {
    let normalized = line
        .trim()
        .trim_end_matches([':', '.'])
        .trim()
        .to_ascii_lowercase();
    let normalized = strip_section_number(&normalized);
    match normalized {
        "abstract" => Some("Abstract"),
        "introduction" => Some("Introduction"),
        "background" => Some("Background"),
        "related work" => Some("Related Work"),
        "method" | "methods" | "methodology" => Some("Methods"),
        "materials and methods" => Some("Materials and Methods"),
        "results" => Some("Results"),
        "experiments" | "experimental results" => Some("Experiments"),
        "discussion" => Some("Discussion"),
        "limitations" => Some("Limitations"),
        "conclusion" | "conclusions" => Some("Conclusion"),
        "references" | "bibliography" => Some("References"),
        "acknowledgments" | "acknowledgements" => Some("Acknowledgments"),
        _ => None,
    }
}

fn strip_section_number(heading: &str) -> &str {
    let bytes = heading.as_bytes();
    let mut end = 0;
    while end < bytes.len() && bytes[end].is_ascii_digit() {
        end += 1;
    }
    if end > 0 && end < bytes.len() {
        if matches!(bytes[end], b'.' | b')') {
            return heading[end + 1..].trim();
        }
        if bytes[end].is_ascii_whitespace() {
            return heading[end..].trim();
        }
    }
    heading
}

fn append_line(target: &mut String, line: &str) {
    if !target.is_empty() {
        target.push('\n');
    }
    target.push_str(line);
}

fn append_continuation(target: &mut String, line: &str) {
    if !target.is_empty() {
        target.push(' ');
    }
    target.push_str(line);
}

fn extract_references(sections: &[PaperSection]) -> Vec<Reference> {
    let Some(section) = sections
        .iter()
        .find(|section| section.title == "References")
    else {
        return Vec::new();
    };

    let mut references: Vec<Reference> = Vec::new();
    for line in section
        .text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
    {
        if let Some((label, text)) = split_numbered_reference(line) {
            references.push(Reference {
                label,
                text: text.to_string(),
            });
        } else if let Some(reference) = references.last_mut() {
            append_continuation(&mut reference.text, line);
        }
    }
    references
}

fn split_numbered_reference(line: &str) -> Option<(String, &str)> {
    let trimmed = line.trim_start();
    if let Some(rest) = trimmed.strip_prefix('[') {
        let close = rest.find(']')?;
        let label = &rest[..close];
        if !label.is_empty() && label.chars().all(|character| character.is_ascii_digit()) {
            return Some((label.to_string(), rest[close + 1..].trim()));
        }
    }

    let digit_end = trimmed
        .char_indices()
        .take_while(|(_, character)| character.is_ascii_digit())
        .map(|(index, character)| index + character.len_utf8())
        .last()?;
    let marker = trimmed.as_bytes().get(digit_end)?;
    if matches!(marker, b'.' | b')') && trimmed.as_bytes().get(digit_end + 1) == Some(&b' ') {
        let label = trimmed[..digit_end].to_string();
        Some((label, trimmed[digit_end + 2..].trim()))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use paper_models::{Paper, PaperLink};

    fn paper() -> Paper {
        Paper {
            id: "fixture".to_string(),
            title: "Fixture paper".to_string(),
            authors: Vec::new(),
            summary: String::new(),
            published: String::new(),
            doi: None,
            links: vec![PaperLink {
                rel: paper_models::PaperLinkRel::Pdf,
                href: "https://example.test/paper.pdf".to_string(),
                content_type: Some("application/pdf".to_string()),
                title: Some("pdf".to_string()),
            }],
        }
    }

    #[test]
    fn extracts_text_sections_and_numbered_references_from_fixture() {
        let parsed = PdfParser::new()
            .parse(paper(), include_bytes!("../tests/fixtures/sample.pdf"))
            .unwrap();

        assert!(parsed.text.contains("Example Research Paper"));
        assert!(parsed.sections.iter().any(|section| {
            section.title == "Introduction" && section.text.contains("study introduction")
        }));
        assert_eq!(parsed.references.len(), 2);
        assert_eq!(parsed.references[0].label, "1");
        assert!(parsed.references[0].text.contains("Sample reference"));
        assert!(
            parsed.references[0]
                .text
                .contains("Continuation of the citation")
        );
        assert_eq!(parsed.references[1].label, "2");
        assert!(parsed.references[1].text.contains("Second reference"));
    }

    #[test]
    fn rejects_invalid_pdf_input() {
        let error = PdfParser::new().parse(paper(), b"not a PDF").unwrap_err();
        assert!(matches!(error, Error::Parse(_)));
    }

    #[test]
    fn rejects_pdf_without_extractable_text() {
        let error = PdfParser::new()
            .parse(paper(), include_bytes!("../tests/fixtures/blank.pdf"))
            .unwrap_err();
        assert!(matches!(error, Error::NoText));
    }
}
