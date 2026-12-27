//! Lenient deserialization for model-produced JSON.
//!
//! LLM backends regularly emit values whose JSON type differs from the
//! schema: an object where a string was expected, a number encoded as a
//! string, a missing array, or an unknown enum spelling. Failing the whole
//! document on one malformed field destroys an entire literature review, so
//! these helpers coerce whatever the model produced into the closest valid
//! value instead of returning an error.

use crate::{
    CitationStatus, CitationVerification, DateCutoff, Evidence, EvidenceClaim, LiteratureSynthesis,
    PaperReview, RelevanceAssessment, ResearchBrief, SearchTask, StudyType,
};
use serde_json::{Map, Value};

/// Renders any JSON value as human-readable text.
pub fn string_of(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        Value::Number(number) => number.to_string(),
        Value::Bool(flag) => flag.to_string(),
        Value::Array(items) => {
            let parts: Vec<String> = items
                .iter()
                .map(string_of)
                .filter(|text| !text.trim().is_empty())
                .collect();
            parts.join("; ")
        }
        Value::Object(map) => flatten_object(map),
    }
}

fn flatten_object(map: &Map<String, Value>) -> String {
    // A wrapper object around one text value is the most common deviation.
    for key in ["text", "statement", "value", "content", "summary", "result"] {
        if let Some(value) = map.get::<str>(key) {
            let text = string_of(value);
            if !text.trim().is_empty() {
                return text;
            }
        }
    }
    let parts: Vec<String> = map
        .iter()
        .map(|(key, value)| format!("{key}: {}", string_of(value)))
        .collect();
    parts.join("; ")
}

fn required_string(map: &Map<String, Value>, key: &str) -> String {
    map.get::<str>(key).map(string_of).unwrap_or_default()
}

/// First non-empty string among the given keys (models rename fields too).
fn first_string(map: &Map<String, Value>, keys: &[&str]) -> String {
    for key in keys {
        let text = required_string(map, key);
        if !text.trim().is_empty() {
            return text;
        }
    }
    String::new()
}

fn optional_string(map: &Map<String, Value>, key: &str) -> Option<String> {
    let text = required_string(map, key);
    let text = text.trim().to_string();
    (!text.is_empty()).then_some(text)
}

fn percent(map: &Map<String, Value>, keys: &[&str]) -> u8 {
    for key in keys {
        let raw = match map.get::<str>(key) {
            Some(Value::Number(number)) => number.as_f64(),
            Some(Value::String(text)) => text.trim().trim_end_matches('%').parse::<f64>().ok(),
            _ => None,
        };
        if let Some(value) = raw {
            return value.clamp(0.0, 100.0).round() as u8;
        }
    }
    0
}

fn string_list(map: &Map<String, Value>, key: &str) -> Vec<String> {
    match map.get::<str>(key) {
        Some(Value::Array(items)) => items
            .iter()
            .map(string_of)
            .filter(|text| !text.trim().is_empty())
            .collect(),
        Some(value) => {
            let text = string_of(value);
            if text.trim().is_empty() {
                Vec::new()
            } else {
                vec![text]
            }
        }
        None => Vec::new(),
    }
}

fn optional_usize(map: &Map<String, Value>, key: &str) -> Option<usize> {
    let value = match map.get::<str>(key)? {
        Value::Number(number) => number.as_u64(),
        Value::String(text) => text.trim().parse::<u64>().ok(),
        _ => None,
    }?;
    (value > 0).then(|| usize::try_from(value).unwrap_or(usize::MAX))
}

fn claim_list(map: &Map<String, Value>, key: &str) -> Vec<EvidenceClaim> {
    match map.get::<str>(key) {
        Some(Value::Array(items)) => items.iter().map(claim).collect(),
        Some(value) if !matches!(value, Value::Null) => vec![claim(value)],
        _ => Vec::new(),
    }
}

/// Builds a claim from any JSON value; a bare string becomes the statement.
pub fn claim(value: &Value) -> EvidenceClaim {
    let Value::Object(map) = value else {
        return EvidenceClaim {
            statement: string_of(value),
            evidence: Vec::new(),
            confidence_percent: 0,
            uncertainty: None,
        };
    };
    let statement = first_string(
        map,
        &["statement", "text", "claim", "summary", "description"],
    );
    let evidence = match map.get("evidence") {
        Some(Value::Array(items)) => items.iter().map(evidence_item).collect(),
        Some(value) if !matches!(value, Value::Null) => vec![evidence_item(value)],
        _ => Vec::new(),
    };
    EvidenceClaim {
        statement,
        evidence,
        confidence_percent: percent(map, &["confidence_percent", "confidence"]),
        uncertainty: optional_string(map, "uncertainty"),
    }
}

fn evidence_item(value: &Value) -> Evidence {
    let Value::Object(map) = value else {
        return Evidence {
            paper_id: String::new(),
            section: None,
            quote: string_of(value),
        };
    };
    Evidence {
        paper_id: required_string(map, "paper_id"),
        section: optional_string(map, "section"),
        quote: first_string(map, &["quote", "text", "excerpt"]),
    }
}

/// Builds a per-paper review, tolerating missing or oddly typed fields.
pub fn review(value: &Value) -> PaperReview {
    let Value::Object(map) = value else {
        return PaperReview {
            paper_id: String::new(),
            summary: claim(&Value::Null),
            study_type: StudyType::default(),
            conditions: Vec::new(),
            methods: Vec::new(),
            findings: Vec::new(),
            limitations: Vec::new(),
            uncertainties: Vec::new(),
        };
    };
    PaperReview {
        paper_id: required_string(map, "paper_id"),
        summary: claim(map.get("summary").unwrap_or(&Value::Null)),
        study_type: study_type(
            map.get("study_type")
                .or_else(|| map.get("experiment_or_model"))
                .unwrap_or(&Value::Null),
        ),
        conditions: claim_list(map, "conditions"),
        methods: claim_list(map, "methods"),
        findings: claim_list(map, "findings"),
        limitations: claim_list(map, "limitations"),
        uncertainties: string_list(map, "uncertainties"),
    }
}

/// Maps whatever the model wrote about the study kind onto [`StudyType`].
///
/// Models do not stick to the enum: they answer `"experiment"`, `"DFT calculations"`, or a whole
/// sentence. Keyword matching keeps the column meaningful instead of discarding the answer.
pub fn study_type(value: &Value) -> StudyType {
    let text = string_of(value).to_lowercase();
    if text.trim().is_empty() {
        return StudyType::Unclear;
    }
    let experimental = [
        "both",
        "experiment",
        "measurement",
        "synthes",
        "sample",
        "specimen",
        "fabricat",
        "xrd",
        "xps",
        "эксперимент",
        "измерен",
        "синтез",
        "образц",
    ]
    .iter()
    .any(|marker| text.contains(marker));
    let modelled = [
        "both",
        "model",
        "computat",
        "simulation",
        "dft",
        "theoretical",
        "theory",
        "mathemat",
        "analytic",
        "модель",
        "расчёт",
        "расчет",
        "симуляц",
        "теоретич",
        "вычислител",
    ]
    .iter()
    .any(|marker| text.contains(marker));
    match (experimental, modelled) {
        (true, true) => StudyType::Both,
        (true, false) => StudyType::Experimental,
        (false, true) => {
            if text.contains("mathemat") || text.contains("математ") || text.contains("analytic")
            {
                StudyType::MathematicalModel
            } else {
                StudyType::ComputationalModel
            }
        }
        (false, false) => StudyType::Unclear,
    }
}

/// Extracts relevance verdicts from either `{"papers": [...]}` or a bare array.
pub fn relevance_list(value: &Value) -> Vec<RelevanceAssessment> {
    let items = match value {
        Value::Array(items) => items,
        Value::Object(map) => match map.get("papers").or(map.get("relevance")) {
            Some(Value::Array(items)) => items,
            Some(other) => return vec![relevance(other)],
            None => return Vec::new(),
        },
        _ => return Vec::new(),
    };
    items.iter().map(relevance).collect()
}

fn relevance(value: &Value) -> RelevanceAssessment {
    let Value::Object(map) = value else {
        return RelevanceAssessment {
            paper_id: String::new(),
            relevance_percent: 0,
            reason: string_of(value),
        };
    };
    RelevanceAssessment {
        paper_id: required_string(map, "paper_id"),
        relevance_percent: percent(map, &["relevance_percent", "relevance", "score"]),
        reason: first_string(map, &["reason", "justification", "note"]),
    }
}

pub fn synthesis(value: &Value) -> LiteratureSynthesis {
    let empty = || LiteratureSynthesis {
        overview: String::new(),
        themes: Vec::new(),
        agreements: Vec::new(),
        disagreements: Vec::new(),
        coverage_gaps: Vec::new(),
        uncertainties: Vec::new(),
    };
    let Value::Object(map) = value else {
        return empty();
    };
    LiteratureSynthesis {
        overview: first_string(map, &["overview", "summary", "conclusion"]),
        themes: claim_list(map, "themes"),
        agreements: claim_list(map, "agreements"),
        disagreements: claim_list(map, "disagreements"),
        coverage_gaps: claim_list(map, "coverage_gaps"),
        uncertainties: string_list(map, "uncertainties"),
    }
}

fn citation_status(value: &Value) -> CitationStatus {
    match string_of(value).trim().to_ascii_lowercase().as_str() {
        "matched" => CitationStatus::Matched,
        "ambiguous" => CitationStatus::Ambiguous,
        _ => CitationStatus::Unmatched,
    }
}

pub fn citation(value: &Value) -> CitationVerification {
    let Value::Object(map) = value else {
        return CitationVerification {
            source_paper_id: String::new(),
            reference_label: String::new(),
            reference_text: string_of(value),
            status: CitationStatus::Unmatched,
            matched_paper_id: None,
            candidate_paper_ids: Vec::new(),
            confidence_percent: 0,
            uncertainty: None,
        };
    };
    CitationVerification {
        source_paper_id: required_string(map, "source_paper_id"),
        reference_label: required_string(map, "reference_label"),
        reference_text: required_string(map, "reference_text"),
        status: citation_status(map.get("status").unwrap_or(&Value::Null)),
        matched_paper_id: optional_string(map, "matched_paper_id"),
        candidate_paper_ids: string_list(map, "candidate_paper_ids"),
        confidence_percent: percent(map, &["confidence_percent", "confidence"]),
        uncertainty: optional_string(map, "uncertainty"),
    }
}

/// Extracts the citation list from either `{"citations": [...]}` or a bare array.
pub fn citation_list(value: &Value) -> Vec<CitationVerification> {
    match value {
        Value::Array(items) => items.iter().map(citation).collect(),
        Value::Object(map) => match map.get("citations") {
            Some(Value::Array(items)) => items.iter().map(citation).collect(),
            Some(other) => vec![citation(other)],
            None => Vec::new(),
        },
        _ => Vec::new(),
    }
}

fn cutoff(map: &Map<String, Value>) -> Option<DateCutoff> {
    let Value::Object(value) = map.get("published_since")? else {
        return None;
    };
    let year = match value.get("year")? {
        Value::Number(number) => number.as_u64(),
        Value::String(text) => text.trim().parse::<u64>().ok(),
        _ => None,
    }?;
    let year = u16::try_from(year).ok()?;
    let small = |key: &str| {
        value
            .get(key)
            .and_then(|value| match value {
                Value::Number(number) => number.as_u64(),
                Value::String(text) => text.trim().parse::<u64>().ok(),
                _ => None,
            })
            .and_then(|value| u8::try_from(value).ok())
    };
    DateCutoff::new(year, small("month"), small("day"))
}

fn search_task(value: &Value) -> SearchTask {
    let Value::Object(map) = value else {
        return SearchTask {
            query: string_of(value),
            purpose: String::new(),
            key_concepts: Vec::new(),
            published_since: None,
            max_results: None,
        };
    };
    SearchTask {
        query: first_string(map, &["query", "search_query", "text"]),
        purpose: required_string(map, "purpose"),
        key_concepts: string_list(map, "key_concepts"),
        published_since: cutoff(map),
        max_results: optional_usize(map, "max_results"),
    }
}

pub fn brief(value: &Value) -> ResearchBrief {
    let Value::Object(map) = value else {
        return ResearchBrief {
            objective: string_of(value),
            search_tasks: Vec::new(),
            inclusion_criteria: Vec::new(),
            exclusion_criteria: Vec::new(),
            uncertainties: Vec::new(),
        };
    };
    ResearchBrief {
        objective: first_string(map, &["objective", "goal", "topic"]),
        search_tasks: match map.get("search_tasks") {
            Some(Value::Array(items)) => items.iter().map(search_task).collect(),
            Some(value) if !matches!(value, Value::Null) => vec![search_task(value)],
            _ => Vec::new(),
        },
        inclusion_criteria: string_list(map, "inclusion_criteria"),
        exclusion_criteria: string_list(map, "exclusion_criteria"),
        uncertainties: string_list(map, "uncertainties"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coerces_a_map_statement_into_text() {
        let value: Value = serde_json::from_str(
            r#"{"paper_id":"p1","summary":{"statement":{"ru":"Текст"},"evidence":[],"confidence_percent":"85%"}}"#,
        )
        .unwrap();
        let review = review(&value);
        assert_eq!(review.summary.statement, "ru: Текст");
        assert_eq!(review.summary.confidence_percent, 85);
    }

    #[test]
    fn missing_fields_default_instead_of_failing() {
        let value: Value = serde_json::from_str(r#"{"paper_id":"p1"}"#).unwrap();
        let review = review(&value);
        assert_eq!(review.paper_id, "p1");
        assert!(review.summary.statement.is_empty());
        assert!(review.methods.is_empty());
        assert_eq!(review.study_type, StudyType::Unclear);
        assert!(review.conditions.is_empty());
    }

    #[test]
    fn reads_study_type_and_conditions() {
        let value: Value = serde_json::from_str(
            r#"{"paper_id":"p1","study_type":"both","conditions":[{"statement":"PBE0, 300 K"}]}"#,
        )
        .unwrap();
        let review = review(&value);
        assert_eq!(review.study_type, StudyType::Both);
        assert_eq!(review.conditions[0].statement, "PBE0, 300 K");
    }

    #[test]
    fn study_type_falls_back_to_keyword_matching() {
        assert_eq!(
            study_type(&Value::String("Эксперимент: синтез образцов".to_string())),
            StudyType::Experimental
        );
        assert_eq!(
            study_type(&Value::String("DFT calculations".to_string())),
            StudyType::ComputationalModel
        );
        assert_eq!(
            study_type(&Value::String("analytical model".to_string())),
            StudyType::MathematicalModel
        );
        assert_eq!(
            study_type(&Value::String("synthesis and DFT modelling".to_string())),
            StudyType::Both
        );
        assert_eq!(
            study_type(&Value::String("review".to_string())),
            StudyType::Unclear
        );
        assert_eq!(study_type(&Value::Null), StudyType::Unclear);
    }

    #[test]
    fn relevance_accepts_wrapped_or_bare_arrays() {
        let wrapped: Value = serde_json::from_str(
            r#"{"papers":[{"paper_id":"p1","relevance_percent":"120","reason":"по теме"}]}"#,
        )
        .unwrap();
        let assessments = relevance_list(&wrapped);
        assert_eq!(assessments.len(), 1);
        assert_eq!(assessments[0].paper_id, "p1");
        assert_eq!(assessments[0].relevance_percent, 100);
        let bare: Value =
            serde_json::from_str(r#"[{"paper_id":"p2","score":40,"reason":"крайне далеко"}]"#)
                .unwrap();
        assert_eq!(relevance_list(&bare)[0].relevance_percent, 40);
        assert!(relevance_list(&Value::Null).is_empty());
    }

    #[test]
    fn clamps_out_of_range_confidence() {
        let value: Value =
            serde_json::from_str(r#"{"statement":"s","confidence_percent":1000}"#).unwrap();
        assert_eq!(claim(&value).confidence_percent, 100);
        let value: Value =
            serde_json::from_str(r#"{"statement":"s","confidence_percent":-5}"#).unwrap();
        assert_eq!(claim(&value).confidence_percent, 0);
    }

    #[test]
    fn bare_string_becomes_a_claim_statement() {
        let value = Value::String("Просто текст".to_string());
        assert_eq!(claim(&value).statement, "Просто текст");
    }

    #[test]
    fn citations_accept_wrapped_or_bare_arrays() {
        let wrapped: Value = serde_json::from_str(
            r#"{"citations":[{"status":"MATCHED","confidence_percent":120}]}"#,
        )
        .unwrap();
        let citations = citation_list(&wrapped);
        assert_eq!(citations.len(), 1);
        assert_eq!(citations[0].status, CitationStatus::Matched);
        assert_eq!(citations[0].confidence_percent, 100);
        let bare: Value = serde_json::from_str(r#"[{"status":"weird"}]"#).unwrap();
        assert_eq!(citation_list(&bare)[0].status, CitationStatus::Unmatched);
    }

    #[test]
    fn brief_tolerates_bad_search_tasks() {
        let value: Value = serde_json::from_str(
            r#"{"objective":"цель","search_tasks":[{"query":"q","published_since":{"year":"19xx"}}],"uncertainties":"одна строка"}"#,
        )
        .unwrap();
        let brief = brief(&value);
        assert_eq!(brief.search_tasks.len(), 1);
        assert!(brief.search_tasks[0].published_since.is_none());
        assert_eq!(brief.uncertainties, vec!["одна строка".to_string()]);
    }
}
