use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchQuery {
    pub text: String,
    pub max_results: Option<usize>,
    pub start: Option<usize>,
    pub sort: Option<(SortBy, SortOrder)>,
}

impl SearchQuery {
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            max_results: None,
            start: None,
            sort: None,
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
}

impl Default for SearchQuery {
    fn default() -> Self {
        Self::new(String::new())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaperLinkRel {
    Pdf,
    Abstract,
    Doi,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaperLink {
    pub rel: PaperLinkRel,
    pub href: String,
    pub content_type: Option<String>,
    pub title: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paper {
    pub id: String,
    pub title: String,
    pub authors: Vec<String>,
    pub summary: String,
    pub published: String,
    pub doi: Option<String>,
    pub links: Vec<PaperLink>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchResults {
    pub papers: Vec<Paper>,
    pub total_results: usize,
    pub start: usize,
    pub items_per_page: usize,
}
