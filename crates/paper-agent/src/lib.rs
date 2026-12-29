use paper_models::{
    CitationVerification, LiteratureSynthesis, Paper, PaperReview, RelevanceAssessment,
    ResearchBrief, lenient,
};
use paper_parsing::{PaperSection, ParsedPaper};
use paper_review::{AgentBackend, AgentFuture, ReviewError};
use reqwest::{Client, Url};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{env, io, time::Duration};
use thiserror::Error;

const DEFAULT_BASE_URL: &str = "https://api.openai.com/v1";
const DEFAULT_MODEL: &str = "gpt-4o-mini";
const DEFAULT_TIMEOUT_SECONDS: u64 = 600;
const DEFAULT_MAX_TOKENS: u32 = 8_192;
const DEFAULT_SCHEMA_RETRIES: u32 = 2;
const MAX_SCHEMA_RETRIES: u32 = 10;
/// Characters of article body the reviewer sees. Long papers are trimmed section-wise so the
/// Methods/Results/Conclusion parts survive instead of the tail of the reference list.
const DEFAULT_PAPER_TEXT_CHARS: usize = 180_000;
/// Characters of abstract per candidate sent to the relevance screening call.
const SCREENING_ABSTRACT_CHARS: usize = 1_200;

/// Free-text values are rendered into an English-language report, so the model must answer in
/// English while JSON keys, paper IDs, search queries and quotes stay exactly as required.
const ENGLISH_OUTPUT_INSTRUCTION: &str = "Write every free-text value (objective, purpose, key \
concepts, inclusion and exclusion criteria, uncertainties, reasons, and all claim statements) in \
English. Keep JSON keys in English. Write search task queries in English because they are sent \
to bibliographic APIs. Keep paper_id values unchanged and quote evidence verbatim in the \
original language of the supplied source text.";

#[derive(Debug, Error)]
pub enum AgentConfigError {
    #[error("{0} must be set")]
    MissingEnvironmentVariable(&'static str),
    #[error("invalid {name}: {reason}")]
    InvalidValue { name: &'static str, reason: String },
    #[error("could not read {name}_FILE ({path}): {source}")]
    SecretFile {
        name: &'static str,
        path: String,
        #[source]
        source: io::Error,
    },
}

#[derive(Debug, Clone)]
pub struct OpenAiConfig {
    pub api_key: String,
    pub base_url: String,
    pub model: String,
    pub timeout: Duration,
    pub max_tokens: u32,
    /// Extra attempts when the model answers with JSON that does not fit the expected shape.
    pub schema_retries: u32,
    /// How much of each article body is sent to the reviewer.
    pub paper_text_chars: usize,
}

impl OpenAiConfig {
    pub fn from_env() -> Result<Self, AgentConfigError> {
        let api_key = env_value("OPENAI_API_KEY", "GATEWAY_API_KEY")?
            .filter(|value| !value.trim().is_empty() && value.trim() == value)
            .ok_or(AgentConfigError::MissingEnvironmentVariable(
                "OPENAI_API_KEY or GATEWAY_API_KEY",
            ))?;
        let base_url = env_value("OPENAI_BASE_URL", "GATEWAY_BASE_URL")?
            .unwrap_or_else(|| DEFAULT_BASE_URL.into());
        let model =
            env_value("OPENAI_MODEL", "GATEWAY_MODEL")?.unwrap_or_else(|| DEFAULT_MODEL.into());
        let timeout_seconds = parse_env_u64("OPENAI_TIMEOUT_SECONDS", DEFAULT_TIMEOUT_SECONDS)?;
        let max_tokens = parse_env_u32("OPENAI_MAX_TOKENS", DEFAULT_MAX_TOKENS)?;
        let schema_retries =
            parse_env_u32_allow_zero("OPENAI_SCHEMA_RETRIES", DEFAULT_SCHEMA_RETRIES)?;
        let paper_text_chars =
            parse_env_usize("PAPERS_REVIEW_TEXT_CHARS", DEFAULT_PAPER_TEXT_CHARS)?;
        if model.trim().is_empty() || model.trim() != model {
            return Err(AgentConfigError::InvalidValue {
                name: "OPENAI_MODEL",
                reason: "must not be empty".to_string(),
            });
        }
        Ok(Self {
            api_key,
            base_url,
            model,
            timeout: Duration::from_secs(timeout_seconds),
            max_tokens,
            schema_retries,
            paper_text_chars,
        })
    }
}

pub struct OpenAiAgentBackend {
    client: Client,
    api_key: String,
    endpoint: Url,
    model: String,
    max_tokens: u32,
    schema_retries: u32,
    paper_text_chars: usize,
}

impl OpenAiAgentBackend {
    pub fn new(config: OpenAiConfig) -> Result<Self, AgentConfigError> {
        if config.api_key.trim().is_empty() || config.api_key.trim() != config.api_key {
            return Err(AgentConfigError::InvalidValue {
                name: "OPENAI_API_KEY",
                reason: "must not be empty or contain surrounding whitespace".to_string(),
            });
        }
        if config.model.trim().is_empty() || config.model.trim() != config.model {
            return Err(AgentConfigError::InvalidValue {
                name: "OPENAI_MODEL",
                reason: "must not be empty or contain surrounding whitespace".to_string(),
            });
        }
        if config.timeout.is_zero() {
            return Err(AgentConfigError::InvalidValue {
                name: "OPENAI_TIMEOUT_SECONDS",
                reason: "must be greater than zero".to_string(),
            });
        }
        if config.max_tokens == 0 {
            return Err(AgentConfigError::InvalidValue {
                name: "OPENAI_MAX_TOKENS",
                reason: "must be greater than zero".to_string(),
            });
        }
        if config.schema_retries > MAX_SCHEMA_RETRIES {
            return Err(AgentConfigError::InvalidValue {
                name: "OPENAI_SCHEMA_RETRIES",
                reason: format!("must be {MAX_SCHEMA_RETRIES} or lower"),
            });
        }
        let endpoint = completion_endpoint(&config.base_url)?;
        let client = Client::builder()
            .timeout(config.timeout)
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|error| AgentConfigError::InvalidValue {
                name: "OPENAI_TIMEOUT_SECONDS",
                reason: error.to_string(),
            })?;
        Ok(Self {
            client,
            api_key: config.api_key,
            endpoint,
            model: config.model,
            max_tokens: config.max_tokens,
            schema_retries: config.schema_retries,
            paper_text_chars: if config.paper_text_chars == 0 {
                DEFAULT_PAPER_TEXT_CHARS
            } else {
                config.paper_text_chars
            },
        })
    }

    async fn generate<T>(
        &self,
        model: &str,
        system_prompt: &str,
        input: &impl Serialize,
        validate: impl Fn(&Value) -> Option<String>,
        parse: impl Fn(&Value) -> T,
    ) -> paper_review::Result<T> {
        let system_prompt = format!("{system_prompt} {ENGLISH_OUTPUT_INSTRUCTION}");
        let input = serde_json::to_string(input).map_err(|error| {
            ReviewError::Backend(format!("could not encode model input: {error}"))
        })?;
        let mut messages = vec![
            ChatMessage {
                role: "system".to_string(),
                content: system_prompt,
            },
            ChatMessage {
                role: "user".to_string(),
                content: input,
            },
        ];
        let mut last_error = "model returned no usable JSON content".to_string();
        for attempt in 0..=self.schema_retries {
            let request = ChatCompletionRequest {
                model,
                max_tokens: self.max_tokens,
                messages: &messages,
                response_format: ResponseFormat {
                    format_type: "json_object",
                },
            };
            let response = self
                .client
                .post(self.endpoint.clone())
                .bearer_auth(&self.api_key)
                .json(&request)
                .send()
                .await
                .map_err(|error| ReviewError::Backend(format!("model request failed: {error}")))?;
            let status = response.status();
            let body = response.text().await.map_err(|error| {
                ReviewError::Backend(format!("could not read model response: {error}"))
            })?;
            if !status.is_success() {
                return Err(ReviewError::Backend(format!(
                    "model API returned HTTP {status}: {}",
                    truncate(&body, 2_000)
                )));
            }
            let completion: ChatCompletionResponse =
                serde_json::from_str(&body).map_err(|error| {
                    ReviewError::Backend(format!("invalid model API response: {error}"))
                })?;
            let content = completion
                .choices
                .first()
                .and_then(|choice| choice.message.content.clone())
                .filter(|content| !content.trim().is_empty());
            let Some(content) = content else {
                last_error = "model returned no JSON content".to_string();
                self.ask_for_correction(&mut messages, None, &last_error, attempt);
                continue;
            };
            match serde_json::from_str::<Value>(&content) {
                Err(error) => {
                    last_error = format!("model output was not valid JSON: {error}");
                }
                Ok(value) => match validate(&value) {
                    None => return Ok(parse(&value)),
                    Some(reason) => last_error = reason,
                },
            }
            self.ask_for_correction(&mut messages, Some(&content), &last_error, attempt);
        }
        Err(ReviewError::Backend(format!(
            "invalid structured model output after {} attempts: {last_error}",
            self.schema_retries + 1
        )))
    }

    /// Feeds the rejected answer back so the next attempt can fix the exact problem.
    fn ask_for_correction(
        &self,
        messages: &mut Vec<ChatMessage>,
        previous: Option<&str>,
        reason: &str,
        attempt: u32,
    ) {
        if attempt >= self.schema_retries {
            return;
        }
        if let Some(previous) = previous {
            messages.push(ChatMessage {
                role: "assistant".to_string(),
                content: truncate(previous, 8_000),
            });
        }
        messages.push(ChatMessage {
            role: "user".to_string(),
            content: format!(
                "Your previous answer did not match the required JSON shape: {reason}. \
                 Reply again with only a corrected JSON object that follows the instructions."
            ),
        });
    }
}

impl AgentBackend for OpenAiAgentBackend {
    fn plan<'a>(&'a self, prompt: &'a str) -> AgentFuture<'a, ResearchBrief> {
        self.plan_with_model(prompt, &self.model)
    }

    fn plan_with_model<'a>(
        &'a self,
        prompt: &'a str,
        model: &'a str,
    ) -> AgentFuture<'a, ResearchBrief> {
        Box::pin(async move {
            self.generate(
                model,
                "Plan a literature research job. Return one JSON object with exactly these keys: \
                 {\"objective\": string, \"search_tasks\": [{\"query\": string, \"purpose\": string, \
                 \"key_concepts\": [string], \"published_since\": {\"year\": number, \"month\": number, \
                 \"day\": number} or null, \"max_results\": number}], \"inclusion_criteria\": [string], \
                 \"exclusion_criteria\": [string], \"uncertainties\": [string]}. All values must be \
                 JSON strings or numbers, never nested objects. Create 3-8 concise, \
                 searchable tasks, request 5-10 results per task, and explicitly record uncertainties. \
                 Every query must combine ALL core concepts of the request (the exact material or \
                 system, the method or treatment, and the target property when one is named); a \
                 query about only one of them retrieves off-topic work. Use short keyword phrases, \
                 not sentences, and include the standard spelling variants of the core material \
                 (for example both \"alpha-Ga2O3\" and \"corundum Ga2O3\") across the task set so \
                 niche subtopics are covered. State the core concepts as explicit inclusion_criteria \
                 and name the near-miss topics to reject as exclusion_criteria (for example a \
                 different phase of the same material, or the same method applied to a different \
                 material).",
                &serde_json::json!({ "research_request": prompt }),
                |value| require_fields(value, &["objective", "search_tasks"]),
                lenient::brief,
            )
            .await
        })
    }

    fn screen_relevance<'a>(
        &'a self,
        brief: &'a ResearchBrief,
        candidates: &'a [Paper],
    ) -> AgentFuture<'a, Vec<RelevanceAssessment>> {
        self.screen_relevance_with_model(brief, candidates, &self.model)
    }

    fn screen_relevance_with_model<'a>(
        &'a self,
        brief: &'a ResearchBrief,
        candidates: &'a [Paper],
        model: &'a str,
    ) -> AgentFuture<'a, Vec<RelevanceAssessment>> {
        Box::pin(async move {
            let catalog = candidates
                .iter()
                .map(|paper| {
                    serde_json::json!({
                        "paper_id": paper.id,
                        "title": paper.title,
                        "published": paper.published,
                        "abstract": truncate_chars(&paper.summary, SCREENING_ABSTRACT_CHARS),
                    })
                })
                .collect::<Vec<_>>();
            self.generate(
                model,
                "Decide which candidate papers belong in a review for the supplied research brief. \
                 Judge only by title and abstract. Return one JSON object \
                 {\"papers\": [{\"paper_id\": string, \"relevance_percent\": number between 0 and 100, \
                 \"reason\": string}]}. Include every candidate exactly once and never invent an ID. \
                 Apply the brief's inclusion and exclusion criteria strictly. Score 80-100 only \
                 when the paper matches ALL core concepts of the objective (the exact material or \
                 system AND the requested method or treatment). Score 50-79 only for a close, \
                 explicitly justified comparison that still concerns the core material or system. \
                 Score 0-49 when any core concept is missing or replaced: a different material, a \
                 different phase or polymorph than the one requested, a different method, generic \
                 reviews, and papers that only mention the requested topic in passing. A shared \
                 method alone (for example the same implantation or doping technique on an \
                 unrelated material) is not relevance. When the abstract is too vague to confirm \
                 the core concepts, score below 50. Keep each reason to one short sentence naming \
                 which core concepts match or are missing.",
                &serde_json::json!({ "research_brief": brief, "candidates": catalog }),
                |value| {
                    match value.get("papers") {
                        Some(Value::Array(items)) if !items.is_empty() => None,
                        _ => Some("the answer must contain a non-empty \"papers\" array".to_string()),
                    }
                },
                lenient::relevance_list,
            )
            .await
        })
    }

    fn review_paper<'a>(&'a self, paper: &'a ParsedPaper) -> AgentFuture<'a, PaperReview> {
        self.review_paper_with_model(paper, &self.model)
    }

    fn review_paper_with_model<'a>(
        &'a self,
        paper: &'a ParsedPaper,
        model: &'a str,
    ) -> AgentFuture<'a, PaperReview> {
        Box::pin(async move {
            let budget = self.paper_text_chars;
            let text = select_paper_text(paper, budget);
            self.generate(
                model,
                "Review this paper using only the supplied text. Read the whole article body, not \
                 only the abstract: the abstract is context, while study kind, conditions, and \
                 results must come from the Introduction, Methods, Results, and Conclusion sections \
                 when they are present. Return one JSON object with exactly these keys: \
                 {\"paper_id\": string, \"summary\": claim, \"study_type\": one of \"experimental\", \
                 \"computational_model\", \"mathematical_model\", \"both\", \"unclear\", \
                 \"conditions\": [claim], \"methods\": [claim], \"findings\": [claim], \
                 \"limitations\": [claim], \"uncertainties\": [string]} where claim is \
                 {\"statement\": string, \"evidence\": [{\"paper_id\": string, \"quote\": string, \
                 \"section\": string or null}], \"confidence_percent\": number between 0 and 100, \
                 \"uncertainty\": string or null}. \
                 \"study_type\" says only whether the work reports measurements or synthesis \
                 (experimental), calculations or simulations (computational_model), derivations or \
                 analytic theory (mathematical_model), both kinds together (both), or cannot be \
                 told from the text (unclear). \
                 \"conditions\" holds the setup of that experiment or model: materials and samples, \
                 temperatures and pressures, software, functionals or basis sets, datasets, \
                 equipment, and the range of parameters varied. Give one short claim per condition \
                 group and leave the array empty when the text states no conditions. \
                 \"findings\" holds 2-4 claims with the main results only, each stating the effect \
                 and its number or direction when the text gives one; skip background, motivation, \
                 and restated methods. \
                 Every claim statement must be a JSON string, never an object. Evidence quotes must \
                 be exact contiguous excerpts copied from the supplied paper text; use an empty \
                 evidence array when you cannot quote and explain the gap in uncertainty instead. \
                 Any section value must exactly match a supplied section title.",
                &serde_json::json!({
                    "paper_id": paper.paper.id,
                    "title": paper.paper.title,
                    "authors": paper.paper.authors,
                    "published": paper.paper.published,
                    "abstract": paper.paper.summary,
                    "text": text,
                    "text_was_truncated": text.len() < paper.text.len(),
                    "sections": paper.sections.iter().map(|section| &section.title)
                        .collect::<Vec<_>>(),
                }),
                |value| {
                    require_fields(value, &["paper_id", "summary"])
                        .or_else(|| require_claim_statement(value, "summary"))
                },
                lenient::review,
            )
            .await
        })
    }

    fn synthesize<'a>(
        &'a self,
        brief: &'a ResearchBrief,
        reviews: &'a [PaperReview],
    ) -> AgentFuture<'a, LiteratureSynthesis> {
        self.synthesize_with_model(brief, reviews, &self.model)
    }

    fn synthesize_with_model<'a>(
        &'a self,
        brief: &'a ResearchBrief,
        reviews: &'a [PaperReview],
        model: &'a str,
    ) -> AgentFuture<'a, LiteratureSynthesis> {
        Box::pin(async move {
            self.generate(
                model,
                "Synthesize the supplied, evidence-grounded paper reviews. Return one JSON object \
                 with exactly these keys: {\"overview\": string, \"themes\": [claim], \
                 \"agreements\": [claim], \"disagreements\": [claim], \"coverage_gaps\": [claim], \
                 \"uncertainties\": [string]} where claim is {\"statement\": string, \"evidence\": \
                 [{\"paper_id\": string, \"quote\": string, \"section\": string or null}], \
                 \"confidence_percent\": number, \"uncertainty\": string or null}. \"overview\" is \
                 one short English paragraph (2-4 plain sentences) summarising what the whole set of \
                 reviewed works says about the research brief: which question the field actually \
                 answers, what is established, and what remains open. Do not list paper titles and \
                 do not repeat the abstracts. Every statement must be a JSON string, never an \
                 object. Evidence must reuse exact quotes and paper IDs from the supplied reviews. Do \
                 not create new evidence or claims that exceed the input reviews.",
                &serde_json::json!({ "research_brief": brief, "paper_reviews": reviews }),
                |value| require_array_fields(value, &["themes", "agreements", "disagreements", "coverage_gaps"]),
                lenient::synthesis,
            )
            .await
        })
    }

    fn verify_citations<'a>(
        &'a self,
        papers: &'a [ParsedPaper],
    ) -> AgentFuture<'a, Vec<CitationVerification>> {
        self.verify_citations_with_model(papers, &self.model)
    }

    fn verify_citations_with_model<'a>(
        &'a self,
        papers: &'a [ParsedPaper],
        model: &'a str,
    ) -> AgentFuture<'a, Vec<CitationVerification>> {
        Box::pin(async move {
            let sources = papers
                .iter()
                .map(|paper| {
                    serde_json::json!({
                        "paper_id": paper.paper.id,
                        "title": paper.paper.title,
                        "references": paper.references.iter().map(|reference| {
                            serde_json::json!({
                                "label": reference.label,
                                "text": reference.text,
                            })
                        }).collect::<Vec<_>>(),
                    })
                })
                .collect::<Vec<_>>();
            let catalog = papers
                .iter()
                .map(|paper| {
                    serde_json::json!({
                        "paper_id": paper.paper.id,
                        "title": paper.paper.title,
                        "authors": paper.paper.authors,
                        "published": paper.paper.published,
                        "doi": paper.paper.doi,
                    })
                })
                .collect::<Vec<_>>();
            let citations = self
                .generate(
                model,
                "Verify every extracted reference against the supplied paper catalog. Return a JSON \
                 object {\"citations\": [...]} where each item has source_paper_id, reference_label, \
                 reference_text copied exactly, status (\"matched\", \"unmatched\", or \"ambiguous\"), \
                 matched_paper_id (string or null), candidate_paper_ids (array of strings), \
                 confidence_percent (number), and uncertainty (string or null). \
                 Return exactly one item per supplied reference. A matched result names one catalog \
                 paper and has no candidates. An unmatched result has no match/candidates and \
                 explains uncertainty. An ambiguous result names at least two catalog candidates.",
                &serde_json::json!({ "sources": sources, "paper_catalog": catalog }),
                |value| {
                    match value.get("citations").or(value.get("verifications")) {
                        Some(Value::Array(_)) => None,
                        _ if value.is_array() => None,
                        _ => Some(
                            "the answer must be an object with a citations array".to_string(),
                        ),
                    }
                },
                lenient::citation_list,
            )
            .await?;
            Ok(citations)
        })
    }
}

#[derive(Serialize)]
struct ChatCompletionRequest<'a> {
    model: &'a str,
    max_tokens: u32,
    messages: &'a [ChatMessage],
    response_format: ResponseFormat<'a>,
}

#[derive(Serialize, Clone)]
struct ChatMessage {
    role: String,
    content: String,
}

#[derive(Serialize)]
struct ResponseFormat<'a> {
    #[serde(rename = "type")]
    format_type: &'a str,
}

#[derive(Deserialize)]
struct ChatCompletionResponse {
    choices: Vec<ChatChoice>,
}

#[derive(Deserialize)]
struct ChatChoice {
    message: ChatResponseMessage,
}

#[derive(Deserialize)]
struct ChatResponseMessage {
    content: Option<String>,
}

fn completion_endpoint(base_url: &str) -> Result<Url, AgentConfigError> {
    let mut url = Url::parse(base_url).map_err(|error| AgentConfigError::InvalidValue {
        name: "OPENAI_BASE_URL",
        reason: error.to_string(),
    })?;
    let local_http_host = url.host_str().is_some_and(is_local_or_private_host);
    if !matches!(url.scheme(), "http" | "https")
        || url.host_str().is_none()
        || (url.scheme() == "http" && !local_http_host)
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(AgentConfigError::InvalidValue {
            name: "OPENAI_BASE_URL",
            reason: "must be an HTTP(S) base URL without credentials, query, or fragment"
                .to_string(),
        });
    }
    let path = format!("{}/chat/completions", url.path().trim_end_matches('/'));
    url.set_path(&path);
    Ok(url)
}

fn is_local_or_private_host(host: &str) -> bool {
    if host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    match host.parse::<std::net::IpAddr>() {
        Ok(std::net::IpAddr::V4(address)) => {
            address.is_loopback() || address.is_private() || address.octets()[..2] == [169, 254]
        }
        Ok(std::net::IpAddr::V6(address)) => {
            address.is_loopback()
                || (address.segments()[0] & 0xfe00) == 0xfc00
                || (address.segments()[0] & 0xffc0) == 0xfe80
        }
        Err(_) => false,
    }
}

fn env_value(
    primary: &'static str,
    fallback: &'static str,
) -> Result<Option<String>, AgentConfigError> {
    for name in [primary, fallback] {
        if let Ok(value) = env::var(name) {
            return Ok(Some(value));
        }
        let file_variable = format!("{name}_FILE");
        if let Ok(path) = env::var(&file_variable) {
            return read_secret_file(name, &path).map(Some);
        }
    }
    Ok(None)
}

fn read_secret_file(name: &'static str, path: &str) -> Result<String, AgentConfigError> {
    let value = std::fs::read_to_string(path).map_err(|source| AgentConfigError::SecretFile {
        name,
        path: path.to_string(),
        source,
    })?;
    Ok(value.trim_end_matches(['\r', '\n']).to_string())
}

fn parse_env_u64(name: &'static str, default: u64) -> Result<u64, AgentConfigError> {
    let Ok(value) = env::var(name) else {
        return Ok(default);
    };
    let parsed = value
        .parse::<u64>()
        .map_err(|error| AgentConfigError::InvalidValue {
            name,
            reason: error.to_string(),
        })?;
    if parsed == 0 {
        return Err(AgentConfigError::InvalidValue {
            name,
            reason: "must be greater than zero".to_string(),
        });
    }
    Ok(parsed)
}

fn parse_env_u32(name: &'static str, default: u32) -> Result<u32, AgentConfigError> {
    let Ok(value) = env::var(name) else {
        return Ok(default);
    };
    let parsed = value
        .parse::<u32>()
        .map_err(|error| AgentConfigError::InvalidValue {
            name,
            reason: error.to_string(),
        })?;
    if parsed == 0 {
        return Err(AgentConfigError::InvalidValue {
            name,
            reason: "must be greater than zero".to_string(),
        });
    }
    Ok(parsed)
}

fn parse_env_u32_allow_zero(name: &'static str, default: u32) -> Result<u32, AgentConfigError> {
    let Ok(value) = env::var(name) else {
        return Ok(default);
    };
    value
        .parse::<u32>()
        .map_err(|error| AgentConfigError::InvalidValue {
            name,
            reason: error.to_string(),
        })
}

fn parse_env_usize(name: &'static str, default: usize) -> Result<usize, AgentConfigError> {
    parse_usize_value(name, env::var(name).ok(), default)
}

/// Resolves one optional integer variable, where unset, empty, and blank all mean "use the
/// default". Compose files pass `${VAR:-}` for exactly that reason.
fn parse_usize_value(
    name: &'static str,
    value: Option<String>,
    default: usize,
) -> Result<usize, AgentConfigError> {
    let Some(value) = value.filter(|value| !value.trim().is_empty()) else {
        return Ok(default);
    };
    value
        .trim()
        .parse::<usize>()
        .map_err(|error| AgentConfigError::InvalidValue {
            name,
            reason: error.to_string(),
        })
}

/// Cheap shape check that catches the most common model deviations before retrying.
fn require_fields(value: &Value, keys: &[&str]) -> Option<String> {
    let object = value.as_object()?;
    let missing: Vec<&str> = keys
        .iter()
        .copied()
        .filter(|key| object.get::<str>(key).is_none_or(Value::is_null))
        .collect();
    if missing.is_empty() {
        None
    } else {
        Some(format!("missing required field(s): {}", missing.join(", ")))
    }
}

fn require_array_fields(value: &Value, keys: &[&str]) -> Option<String> {
    let object = value.as_object()?;
    let wrong: Vec<&str> = keys
        .iter()
        .copied()
        .filter(|key| !object.get::<str>(key).is_some_and(Value::is_array))
        .collect();
    if wrong.is_empty() {
        None
    } else {
        Some(format!("field(s) must be arrays: {}", wrong.join(", ")))
    }
}

fn require_claim_statement(value: &Value, key: &str) -> Option<String> {
    let claim = value.get(key)?;
    match claim {
        Value::Object(map) if map.contains_key("statement") => None,
        Value::Object(map) => Some(format!(
            "{key}.statement is missing; got object with keys: {}",
            map.keys().cloned().collect::<Vec<_>>().join(", ")
        )),
        _ => None,
    }
}

fn truncate(value: &str, max_chars: usize) -> String {
    let mut chars = value.chars();
    let truncated = chars.by_ref().take(max_chars).collect::<String>();
    if chars.next().is_some() {
        format!("{truncated}\n[Paper text truncated to {max_chars} characters]")
    } else {
        truncated
    }
}

/// Cuts a string to `max_chars` without adding a marker, so the result stays a verbatim
/// substring of the original and quoted evidence can still be matched against it.
fn truncate_chars(value: &str, max_chars: usize) -> String {
    value.chars().take(max_chars).collect()
}

/// Section titles worth reading first when an article does not fit into the context budget.
const PREFERRED_SECTION_KEYWORDS: &[&[&str]] = &[
    &["methods", "experiment", "material", "computational"],
    &["results", "finding", "discussion"],
    &["conclusion", "summary"],
    &["introduction", "background"],
];

/// Chooses the portion of the extracted article the model is shown.
///
/// Whole sections are preferred over a head cut: dropping the end of an article would hide the
/// results and conclusions, which is exactly what the review must report. Every emitted block is
/// a verbatim slice of `paper.text`, so evidence quotes remain checkable against the source.
fn select_paper_text(paper: &ParsedPaper, max_chars: usize) -> String {
    if paper.text.chars().count() <= max_chars {
        return paper.text.clone();
    }
    if paper.sections.is_empty() || max_chars == 0 {
        return truncate(&paper.text, max_chars);
    }

    let mut ordered: Vec<&PaperSection> = Vec::new();
    let mut pending: Vec<&PaperSection> = paper.sections.iter().collect();
    for keywords in PREFERRED_SECTION_KEYWORDS {
        let mut next = Vec::with_capacity(pending.len());
        for section in pending.drain(..) {
            let title = section.title.to_lowercase();
            if keywords.iter().any(|keyword| title.contains(keyword)) {
                ordered.push(section);
            } else {
                next.push(section);
            }
        }
        pending = next;
    }
    // Sections that matched no keyword keep their original order after the preferred ones.
    ordered.extend(pending);

    let marker = "\n[Remaining article text omitted due to the context budget]";
    // Keep room for the marker so the assembled text never exceeds the configured budget.
    let marker_chars = if max_chars > marker.chars().count() * 4 {
        marker.chars().count()
    } else {
        0
    };
    let mut selected = String::new();
    let mut used_chars = 0;
    let mut dropped = false;
    for section in ordered {
        let separator: &str = if selected.is_empty() { "" } else { "\n\n" };
        let separator_chars = separator.chars().count();
        let budget = max_chars.saturating_sub(used_chars + separator_chars + marker_chars);
        if budget == 0 {
            dropped = true;
            break;
        }
        let body = truncate_chars(&section.text, budget);
        dropped |= body.chars().count() < section.text.chars().count();
        selected.push_str(separator);
        selected.push_str(&body);
        used_chars += separator_chars + body.chars().count();
    }

    if selected.is_empty() {
        return truncate(&paper.text, max_chars);
    }
    if dropped {
        selected.push_str(marker);
    }
    selected
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{Json, Router, extract::State, http::HeaderMap, routing::post};
    use serde_json::Value;
    use tokio::net::TcpListener;

    async fn completion(
        State((expected, expected_model)): State<(&'static str, &'static str)>,
        headers: HeaderMap,
        Json(request): Json<Value>,
    ) -> Json<Value> {
        assert_eq!(
            headers
                .get("authorization")
                .and_then(|value| value.to_str().ok()),
            Some("Bearer test-provider-key")
        );
        assert_eq!(request["model"], expected_model);
        assert_eq!(request["response_format"]["type"], "json_object");
        assert!(
            request["messages"][0]["content"]
                .as_str()
                .unwrap()
                .contains("in English")
        );
        assert!(
            request["messages"][1]["content"]
                .as_str()
                .unwrap()
                .contains(expected)
        );
        Json(serde_json::json!({
            "choices": [{
                "message": {
                    "content": serde_json::json!({
                        "objective": "test objective",
                        "search_tasks": [{
                            "query": "test query",
                            "purpose": "test purpose",
                            "key_concepts": [],
                            "published_since": null,
                            "max_results": 3
                        }],
                        "inclusion_criteria": [],
                        "exclusion_criteria": [],
                        "uncertainties": []
                    }).to_string()
                }
            }]
        }))
    }

    #[test]
    fn builds_openai_compatible_completion_url() {
        assert_eq!(
            completion_endpoint("https://example.test/v1")
                .unwrap()
                .as_str(),
            "https://example.test/v1/chat/completions"
        );
        assert_eq!(
            completion_endpoint("https://example.test/")
                .unwrap()
                .as_str(),
            "https://example.test/chat/completions"
        );
        assert_eq!(
            completion_endpoint("http://10.50.0.1:4000/v1")
                .unwrap()
                .as_str(),
            "http://10.50.0.1:4000/v1/chat/completions"
        );
    }

    #[test]
    fn rejects_base_urls_with_embedded_credentials_or_non_http_schemes() {
        assert!(completion_endpoint("https://user:pass@example.test/v1").is_err());
        assert!(completion_endpoint("file:///tmp/api").is_err());
        assert!(completion_endpoint("http://model.example/v1").is_err());
    }

    #[test]
    fn rejects_credentials_and_model_names_with_surrounding_whitespace() {
        let config = OpenAiConfig {
            api_key: " test-provider-key".to_string(),
            base_url: "https://example.test/v1".to_string(),
            model: "test-model".to_string(),
            timeout: Duration::from_secs(5),
            max_tokens: 256,
            paper_text_chars: DEFAULT_PAPER_TEXT_CHARS,
            schema_retries: 0,
        };
        assert!(OpenAiAgentBackend::new(config).is_err());

        let config = OpenAiConfig {
            api_key: "test-provider-key".to_string(),
            base_url: "https://example.test/v1".to_string(),
            model: " test-model".to_string(),
            timeout: Duration::from_secs(5),
            max_tokens: 256,
            paper_text_chars: DEFAULT_PAPER_TEXT_CHARS,
            schema_retries: 0,
        };
        assert!(OpenAiAgentBackend::new(config).is_err());
    }

    #[test]
    fn truncates_paper_text_at_character_boundary() {
        assert_eq!(
            truncate("abcde", 3),
            "abc\n[Paper text truncated to 3 characters]"
        );
        assert_eq!(truncate("abc", 3), "abc");
    }

    fn parsed_paper(text: &str, sections: &[(&str, &str)]) -> ParsedPaper {
        ParsedPaper {
            paper: paper_models::Paper {
                id: "paper-1".to_string(),
                title: "Long Article".to_string(),
                authors: Vec::new(),
                summary: String::new(),
                published: "2024".to_string(),
                doi: None,
                links: Vec::new(),
            },
            text: text.to_string(),
            sections: sections
                .iter()
                .map(|(title, body)| PaperSection {
                    title: (*title).to_string(),
                    text: (*body).to_string(),
                })
                .collect(),
            references: Vec::new(),
        }
    }

    #[test]
    fn short_articles_are_passed_to_the_model_untouched() {
        let parsed = parsed_paper("Abc def.", &[("Methods", "Abc def.")]);
        assert_eq!(select_paper_text(&parsed, 100), "Abc def.");
    }

    #[test]
    fn long_articles_are_cut_by_section_priority_not_by_head() {
        let intro = "I".repeat(200);
        let methods = "M".repeat(200);
        let results = "R".repeat(200);
        let conclusions = "C".repeat(200);
        let text = format!("{intro}\n\n{methods}\n\n{results}\n\n{conclusions}");
        let parsed = parsed_paper(
            &text,
            &[
                ("Introduction", intro.as_str()),
                ("Methods", methods.as_str()),
                ("Results and discussion", results.as_str()),
                ("Conclusions", conclusions.as_str()),
            ],
        );

        let marker = "\n[Remaining article text omitted due to the context budget]";
        let selected = select_paper_text(&parsed, 480);

        // Methods and Results fit in full; the tail of Conclusions and the Introduction are cut.
        assert!(selected.contains(&methods));
        assert!(selected.contains(&results));
        assert!(!selected.contains(&intro));
        assert!(!selected.contains(&conclusions));
        assert!(selected.ends_with(marker));
        // Everything shown must stay verbatim so evidence quotes remain checkable.
        let body = selected
            .strip_suffix(marker)
            .expect("truncation must be marked");
        for block in body.split("\n\n") {
            assert!(text.contains(block), "not a verbatim slice: {block}");
        }
    }

    #[test]
    fn articles_without_sections_fall_back_to_a_head_cut() {
        let text = "x".repeat(50);
        let parsed = parsed_paper(&text, &[]);
        assert_eq!(
            select_paper_text(&parsed, 10),
            "x".repeat(10) + "\n[Paper text truncated to 10 characters]"
        );
    }

    #[test]
    fn unset_or_blank_integer_variables_keep_the_default() {
        assert_eq!(parse_usize_value("X", None, 7).unwrap(), 7);
        assert_eq!(parse_usize_value("X", Some(String::new()), 7).unwrap(), 7);
        assert_eq!(
            parse_usize_value("X", Some("   ".to_string()), 7).unwrap(),
            7
        );
        assert_eq!(
            parse_usize_value("X", Some(" 56 ".to_string()), 7).unwrap(),
            56
        );
        assert!(parse_usize_value("X", Some("many".to_string()), 7).is_err());
    }

    #[test]
    fn truncate_chars_never_adds_a_marker() {
        assert_eq!(truncate_chars("abcde", 3), "abc");
        assert_eq!(truncate_chars("привет", 3), "при");
    }

    #[test]
    fn reads_secret_files_and_strips_only_trailing_line_endings() {
        let path = env::temp_dir().join(format!(
            "findpapers-gateway-secret-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::write(&path, "provider-key \r\n").unwrap();

        let secret = read_secret_file("GATEWAY_API_KEY", path.to_str().unwrap()).unwrap();

        std::fs::remove_file(path).unwrap();
        assert_eq!(secret, "provider-key ");
    }

    #[tokio::test]
    async fn sends_prompt_to_configured_openai_compatible_endpoint() {
        let app = Router::new()
            .route("/v1/chat/completions", post(completion))
            .with_state(("requested topic", "selected-model"));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        let backend = OpenAiAgentBackend::new(OpenAiConfig {
            api_key: "test-provider-key".to_string(),
            base_url: format!("http://{address}/v1"),
            model: "default-model".to_string(),
            timeout: Duration::from_secs(5),
            max_tokens: 256,
            paper_text_chars: DEFAULT_PAPER_TEXT_CHARS,
            schema_retries: 0,
        })
        .unwrap();

        let brief = backend
            .plan_with_model("requested topic", "selected-model")
            .await
            .unwrap();
        assert_eq!(brief.objective, "test objective");
        assert_eq!(brief.search_tasks[0].query, "test query");
        server.abort();
    }

    async fn flaky_completion(
        State(attempts): State<std::sync::Arc<std::sync::atomic::AtomicUsize>>,
        Json(request): Json<Value>,
    ) -> Json<Value> {
        let count = attempts.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        // The conversation grows with the correction turn after a rejected answer.
        assert_eq!(
            request["messages"].as_array().unwrap().len(),
            2 + usize::from(count > 0) * 2
        );
        let content = if count == 0 {
            serde_json::json!({ "objective": "test objective" }).to_string()
        } else {
            serde_json::json!({
                "objective": "test objective",
                "search_tasks": [{
                    "query": "test query",
                    "purpose": "test purpose",
                    "key_concepts": [],
                    "published_since": null,
                    "max_results": 3
                }],
                "inclusion_criteria": [],
                "exclusion_criteria": [],
                "uncertainties": []
            })
            .to_string()
        };
        Json(serde_json::json!({ "choices": [{ "message": { "content": content } }] }))
    }

    #[tokio::test]
    async fn retries_a_malformed_answer_with_a_correction_turn() {
        let app = Router::new()
            .route("/v1/chat/completions", post(flaky_completion))
            .with_state(std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0)));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let backend = OpenAiAgentBackend::new(OpenAiConfig {
            api_key: "test-provider-key".to_string(),
            base_url: format!("http://{address}/v1"),
            model: "test-model".to_string(),
            timeout: Duration::from_secs(5),
            max_tokens: 256,
            paper_text_chars: DEFAULT_PAPER_TEXT_CHARS,
            schema_retries: 2,
        })
        .unwrap();

        let brief = backend.plan("requested topic").await.unwrap();

        assert_eq!(brief.search_tasks.len(), 1);
        server.abort();
    }

    #[tokio::test]
    async fn coerces_deviating_field_types_instead_of_failing() {
        // A statement rendered as a nested object is a common gateway deviation; the lenient
        // parser flattens it so the review is not lost.
        let app = Router::new().route(
            "/v1/chat/completions",
            post(|| async {
                axum::Json(serde_json::json!({
                    "choices": [{
                        "message": {
                            "content": serde_json::json!({
                                "paper_id": "paper-1",
                                "summary": {
                                    "statement": { "text": "A flattened summary." },
                                    "evidence": [],
                                    "confidence_percent": "80%",
                                    "uncertainty": null
                                },
                                "methods": [],
                                "findings": [],
                                "limitations": [],
                                "uncertainties": []
                            })
                            .to_string()
                        }
                    }]
                }))
            }),
        );
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let backend = OpenAiAgentBackend::new(OpenAiConfig {
            api_key: "test-provider-key".to_string(),
            base_url: format!("http://{address}/v1"),
            model: "test-model".to_string(),
            timeout: Duration::from_secs(5),
            max_tokens: 256,
            paper_text_chars: DEFAULT_PAPER_TEXT_CHARS,
            schema_retries: 0,
        })
        .unwrap();
        let parsed = ParsedPaper {
            paper: paper_models::Paper {
                id: "paper-1".to_string(),
                title: "Graph Methods".to_string(),
                authors: vec!["A. Author".to_string()],
                summary: "A graph method".to_string(),
                published: "2024".to_string(),
                doi: None,
                links: Vec::new(),
            },
            text: "Abstract\nA graph method ranks candidate papers.".to_string(),
            sections: Vec::new(),
            references: Vec::new(),
        };

        let review = backend.review_paper(&parsed).await.unwrap();

        assert_eq!(review.summary.statement, "A flattened summary.");
        assert_eq!(review.summary.confidence_percent, 80);
        server.abort();
    }
}
