//! Parsing of publisher full-text XML (Elsevier ScienceDirect) into the same
//! `ParsedPaper` shape the PDF parser produces, so reviews and quote checks
//! work identically regardless of the document source.

use crate::{Error, PaperSection, ParsedPaper, Reference, Result};
use paper_models::Paper;
use quick_xml::Reader;
use quick_xml::events::Event;

/// Parses an Elsevier `full-text-retrieval-response`. The original document
/// must be XML (`originalText`); JSON-only responses are rejected.
pub fn parse_elsevier_fulltext(paper: Paper, xml: &str) -> Result<ParsedPaper> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);

    let mut sections: Vec<PaperSection> = Vec::new();
    let mut references: Vec<Reference> = Vec::new();

    // Path of open element local names.
    let mut path: Vec<String> = Vec::new();
    // Section being accumulated: (title, body, paragraph buffer).
    let mut section: Option<(String, String)> = None;
    let mut paragraph = String::new();
    let mut in_head = false;
    let mut reference: Option<(String, String)> = None;
    let mut text_target: Option<String> = None;

    let mut buf = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(event)) => {
                let name = local_name(event.name().as_ref());
                path.push(name.clone());
                match name.as_str() {
                    "head" => in_head = true,
                    "section" => {
                        flush_section(&mut sections, &mut section);
                        section = Some((String::new(), String::new()));
                    }
                    "para" => paragraph.clear(),
                    "reference" => reference = Some((String::new(), String::new())),
                    "abstract" => {
                        flush_section(&mut sections, &mut section);
                        section = Some(("Abstract".to_string(), String::new()));
                    }
                    _ => {}
                }
                if in_head && name == "section-title" {
                    text_target = Some(String::new());
                }
            }
            Ok(Event::End(event)) => {
                let name = local_name(event.name().as_ref());
                match name.as_str() {
                    "head" => {
                        in_head = false;
                        if let Some(title) = text_target.take()
                            && let Some((section_title, _)) = section.as_mut()
                            && !title.trim().is_empty()
                        {
                            *section_title = title.trim().to_string();
                        }
                    }
                    "section-title" if in_head => {
                        if let Some(title) = text_target.take()
                            && let Some((section_title, _)) = section.as_mut()
                            && !title.trim().is_empty()
                        {
                            *section_title = title.trim().to_string();
                        }
                    }
                    "para" => {
                        let text = paragraph.trim();
                        if !text.is_empty() {
                            if let Some((_, body)) = section.as_mut() {
                                if !body.is_empty() {
                                    body.push('\n');
                                }
                                body.push_str(text);
                            }
                            if let Some((_, ref_text)) = reference.as_mut() {
                                if !ref_text.is_empty() {
                                    ref_text.push(' ');
                                }
                                ref_text.push_str(text);
                            }
                        }
                        paragraph.clear();
                    }
                    "section" | "abstract" => {
                        flush_section(&mut sections, &mut section);
                    }
                    "reference" => {
                        if let Some((label, text)) = reference.take() {
                            let text = text.trim().to_string();
                            if !text.is_empty() {
                                references.push(Reference {
                                    label: if label.is_empty() {
                                        format!("[{}]", references.len() + 1)
                                    } else {
                                        format!("[{label}]")
                                    },
                                    text,
                                });
                            }
                        }
                    }
                    _ => {}
                }
                path.pop();
            }
            Ok(Event::Text(event)) => {
                let text = event
                    .unescape()
                    .map_err(|error| Error::Parse(error.to_string()))?;
                if text.trim().is_empty() {
                    continue;
                }
                if let Some(target) = text_target.as_mut() {
                    if !target.is_empty() {
                        target.push(' ');
                    }
                    target.push_str(text.trim());
                } else if in_reference_label(&path) {
                    if let Some((label, _)) = reference.as_mut() {
                        label.push_str(text.trim());
                    }
                } else if !in_head {
                    if !paragraph.is_empty() {
                        paragraph.push(' ');
                    }
                    paragraph.push_str(text.trim());
                }
            }
            Ok(Event::Eof) => break,
            Err(error) => return Err(Error::Parse(error.to_string())),
            _ => {}
        }
        buf.clear();
    }
    flush_section(&mut sections, &mut section);

    let text = sections
        .iter()
        .map(|section| {
            if section.title.is_empty() {
                section.text.clone()
            } else {
                format!("{}\n{}", section.title, section.text)
            }
        })
        .collect::<Vec<_>>()
        .join("\n\n");
    if text.trim().is_empty() {
        return Err(Error::NoText);
    }
    for section in &mut sections {
        if section.title.is_empty() {
            section.title = "Body".to_string();
        }
    }
    Ok(ParsedPaper {
        paper,
        text,
        sections,
        references,
    })
}

fn flush_section(sections: &mut Vec<PaperSection>, section: &mut Option<(String, String)>) {
    if let Some((title, body)) = section.take()
        && !body.trim().is_empty()
    {
        sections.push(PaperSection {
            title,
            text: body.trim().to_string(),
        });
    }
}

fn local_name(name: &[u8]) -> String {
    let name = String::from_utf8_lossy(name);
    name.rsplit(':').next().unwrap_or(&name).to_string()
}

fn in_reference_label(path: &[String]) -> bool {
    path.iter().any(|name| name == "reference")
        && path.last().is_some_and(|name| name == "label")
}
