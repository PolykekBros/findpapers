pub mod lenient;

use serde::{Deserialize, Deserializer, Serialize};
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SortBy {
    Relevance,
    LastUpdatedDate,
    SubmittedDate,
}

impl fmt::Display for SortBy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Relevance => write!(f, "relevance"),
            Self::LastUpdatedDate => write!(f, "lastUpdatedDate"),
            Self::SubmittedDate => write!(f, "submittedDate"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SortOrder {
    Ascending,
    Descending,
}

impl fmt::Display for SortOrder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Ascending => write!(f, "ascending"),
            Self::Descending => write!(f, "descending"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct DateCutoff {
    year: u16,
    month: Option<u8>,
    day: Option<u8>,
}

impl<'de> Deserialize<'de> for DateCutoff {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        #[derive(Deserialize)]
        struct DateCutoffFields {
            year: u16,
            #[serde(default)]
            month: Option<u8>,
            #[serde(default)]
            day: Option<u8>,
        }

        let fields = DateCutoffFields::deserialize(deserializer)?;
        Self::new(fields.year, fields.month, fields.day)
            .ok_or_else(|| serde::de::Error::custom("invalid publication date cutoff"))
    }
}

impl DateCutoff {
    pub fn new(year: u16, month: Option<u8>, day: Option<u8>) -> Option<Self> {
        if year == 0 || day.is_some() && month.is_none() {
            return None;
        }

        if let Some(month) = month {
            if !(1..=12).contains(&month) {
                return None;
            }
            if let Some(day) = day {
                let days_in_month = match month {
                    2 if is_leap_year(year) => 29,
                    2 => 28,
                    4 | 6 | 9 | 11 => 30,
                    _ => 31,
                };
                if day == 0 || day > days_in_month {
                    return None;
                }
            }
        }

        Some(Self { year, month, day })
    }

    pub const fn year(self) -> u16 {
        self.year
    }

    pub const fn month(self) -> Option<u8> {
        self.month
    }

    pub const fn day(self) -> Option<u8> {
        self.day
    }
}

#[allow(clippy::manual_is_multiple_of)]
fn is_leap_year(year: u16) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

#[cfg(test)]
mod tests {
    use super::DateCutoff;

    #[test]
    fn deserialized_date_cutoffs_are_calendar_valid() {
        assert!(serde_json::from_str::<DateCutoff>(r#"{"year":2024,"month":2,"day":29}"#).is_ok());
        assert!(serde_json::from_str::<DateCutoff>(r#"{"year":2023,"month":2,"day":29}"#).is_err());
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchQuery {
    pub text: String,
    pub max_results: Option<usize>,
    pub start: Option<usize>,
    pub sort: Option<(SortBy, SortOrder)>,
    pub published_since: Option<DateCutoff>,
}

impl SearchQuery {
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            max_results: None,
            start: None,
            sort: None,
            published_since: None,
        }
    }

    pub fn max_results(mut self, max_results: usize) -> Self {
        self.max_results = Some(max_results);
        self
    }

    pub fn start(mut self, start: usize) -> Self {
        self.start = Some(start);
        self
    }

    pub fn sort(mut self, sort_by: SortBy, sort_order: SortOrder) -> Self {
        self.sort = Some((sort_by, sort_order));
        self
    }

    pub fn published_since(mut self, cutoff: DateCutoff) -> Self {
        self.published_since = Some(cutoff);
        self
    }
}

impl Default for SearchQuery {
    fn default() -> Self {
        Self::new(String::new())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PaperLinkRel {
    Pdf,
    Abstract,
    Doi,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaperLink {
    pub rel: PaperLinkRel,
    pub href: String,
    pub content_type: Option<String>,
    pub title: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Paper {
    pub id: String,
    pub title: String,
    pub authors: Vec<String>,
    pub summary: String,
    pub published: String,
    pub doi: Option<String>,
    pub links: Vec<PaperLink>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchResults {
    pub papers: Vec<Paper>,
    pub total_results: usize,
    pub start: usize,
    pub items_per_page: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchTask {
    pub query: String,
    pub purpose: String,
    pub key_concepts: Vec<String>,
    pub published_since: Option<DateCutoff>,
    pub max_results: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResearchBrief {
    pub objective: String,
    pub search_tasks: Vec<SearchTask>,
    pub inclusion_criteria: Vec<String>,
    pub exclusion_criteria: Vec<String>,
    pub uncertainties: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Evidence {
    pub paper_id: String,
    pub section: Option<String>,
    pub quote: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvidenceClaim {
    pub statement: String,
    pub evidence: Vec<Evidence>,
    pub confidence_percent: u8,
    pub uncertainty: Option<String>,
}

/// What kind of study a paper reports, as required by the «Эксперимент/модель» column.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StudyType {
    Experimental,
    ComputationalModel,
    MathematicalModel,
    /// The work combines a real measurement/synthesis with modelling.
    Both,
    /// The supplied text does not make the study kind identifiable.
    #[default]
    Unclear,
}

impl StudyType {
    /// Russian label rendered in the report table.
    pub fn label_ru(self) -> &'static str {
        match self {
            Self::Experimental => "Экспериментальная работа",
            Self::ComputationalModel => "Модель (вычислительная)",
            Self::MathematicalModel => "Модель (математическая)",
            Self::Both => "Эксперимент и модель",
            Self::Unclear => "Тип работы не указан",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaperReview {
    pub paper_id: String,
    pub summary: EvidenceClaim,
    /// Whether the work is experimental, model-based, or both.
    pub study_type: StudyType,
    /// Setup of the reported experiment or model (samples, parameters, conditions).
    pub conditions: Vec<EvidenceClaim>,
    pub methods: Vec<EvidenceClaim>,
    pub findings: Vec<EvidenceClaim>,
    pub limitations: Vec<EvidenceClaim>,
    pub uncertainties: Vec<String>,
}

/// Model verdict on how well one candidate paper fits the research brief.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelevanceAssessment {
    pub paper_id: String,
    pub relevance_percent: u8,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiteratureSynthesis {
    /// Short Russian overview of everything the reviewed corpus adds up to.
    #[serde(default)]
    pub overview: String,
    pub themes: Vec<EvidenceClaim>,
    pub agreements: Vec<EvidenceClaim>,
    pub disagreements: Vec<EvidenceClaim>,
    pub coverage_gaps: Vec<EvidenceClaim>,
    pub uncertainties: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CitationStatus {
    Matched,
    Unmatched,
    Ambiguous,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CitationVerification {
    pub source_paper_id: String,
    pub reference_label: String,
    pub reference_text: String,
    pub status: CitationStatus,
    pub matched_paper_id: Option<String>,
    pub candidate_paper_ids: Vec<String>,
    pub confidence_percent: u8,
    pub uncertainty: Option<String>,
}
