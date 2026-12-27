use std::env;

/// How many papers the pipeline is willing to review in full.
///
/// Screening ranks candidates by relevance and keeps at most this many, so the expensive
/// download/parse/review work is bounded regardless of how many hits the providers return.
pub const DEFAULT_MAX_REVIEWED_PAPERS: usize = 30;

/// Selection limits resolved once when the job service is built.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PipelineConfig {
    /// Upper bound on fully reviewed papers per job.
    pub max_reviewed: usize,
    /// Relevance verdicts below this percentage are dropped by screening.
    pub min_relevance_percent: u8,
}

impl Default for PipelineConfig {
    fn default() -> Self {
        Self {
            max_reviewed: DEFAULT_MAX_REVIEWED_PAPERS,
            min_relevance_percent: paper_review::DEFAULT_MIN_RELEVANCE_PERCENT,
        }
    }
}

impl PipelineConfig {
    /// Reads `PAPERS_MAX_REVIEWED_PAPERS` and `PAPERS_MIN_RELEVANCE_PERCENT`, falling back to
    /// the built-in defaults when a variable is unset, empty, or unparsable.
    pub fn from_env() -> Self {
        Self::from_lookup(|name| env::var(name).ok())
    }

    /// Same resolution with the variable source injected, which keeps the defaults testable
    /// without mutating the process environment.
    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Self {
        let defaults = Self::default();
        let number = |name: &str, default: u32| -> u32 {
            lookup(name)
                .map(|value| value.trim().parse::<u32>().ok())
                .unwrap_or(None)
                .filter(|value| *value > 0)
                .unwrap_or(default)
        };
        Self {
            max_reviewed: number("PAPERS_MAX_REVIEWED_PAPERS", defaults.max_reviewed as u32)
                as usize,
            min_relevance_percent: number(
                "PAPERS_MIN_RELEVANCE_PERCENT",
                u32::from(defaults.min_relevance_percent),
            )
            .min(100) as u8,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_apply_when_variables_are_unset_or_empty() {
        let config = PipelineConfig::from_lookup(|name| match name {
            "PAPERS_MAX_REVIEWED_PAPERS" | "PAPERS_MIN_RELEVANCE_PERCENT" => Some(String::new()),
            _ => None,
        });
        assert_eq!(config.max_reviewed, DEFAULT_MAX_REVIEWED_PAPERS);
        assert_eq!(config.min_relevance_percent, 50);
    }

    #[test]
    fn reads_and_clamps_the_configured_limits() {
        let config = PipelineConfig::from_lookup(|name| match name {
            "PAPERS_MAX_REVIEWED_PAPERS" => Some(" 12 ".to_string()),
            "PAPERS_MIN_RELEVANCE_PERCENT" => Some("250".to_string()),
            _ => None,
        });
        assert_eq!(config.max_reviewed, 12);
        assert_eq!(config.min_relevance_percent, 100);
    }

    #[test]
    fn unparsable_or_zero_values_keep_the_defaults() {
        let config = PipelineConfig::from_lookup(|name| match name {
            "PAPERS_MAX_REVIEWED_PAPERS" => Some("0".to_string()),
            "PAPERS_MIN_RELEVANCE_PERCENT" => Some("many".to_string()),
            _ => None,
        });
        assert_eq!(config.max_reviewed, DEFAULT_MAX_REVIEWED_PAPERS);
        assert_eq!(config.min_relevance_percent, 50);
    }
}
