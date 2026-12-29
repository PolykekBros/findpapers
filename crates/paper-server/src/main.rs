use paper_agent::{OpenAiAgentBackend, OpenAiConfig};
use paper_finder::{PaperFinder, PaperSearcher};
use paper_jobs::{FilesystemArtifactStore, PipelineConfig, ResearchJobService, SqliteJobStore};
use paper_parsing::{PdfDownloader, PdfParser};
use paper_providers::{
    ArxivClient, BioRxivClient, CrossrefClient, ElsevierClient, OpenAlexClient, RequestConfig,
    SemanticScholarClient, UnpaywallClient,
};
use paper_server::{
    ServerConfig,
    fulltext::{ElsevierSource, UnpaywallSource},
    serve,
};
use std::{env, error::Error, io::ErrorKind, net::SocketAddr, path::PathBuf, sync::Arc};
use tokio::net::TcpListener;

const DEFAULT_BIND_ADDRESS: &str = "127.0.0.1:8080";
const DEFAULT_DATA_DIRECTORY: &str = "./data";
const INTERRUPTED_MESSAGE: &str = "Job was interrupted by a server restart before it finished.";

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    load_dotenv()?;

    let bind_address = env::var("PAPERS_BIND")
        .unwrap_or_else(|_| DEFAULT_BIND_ADDRESS.to_string())
        .parse::<SocketAddr>()?;
    let api_key = required_env("PAPERS_API_KEY")?;
    let data_directory = PathBuf::from(
        env::var("PAPERS_DATA_DIR").unwrap_or_else(|_| DEFAULT_DATA_DIRECTORY.to_string()),
    );
    std::fs::create_dir_all(&data_directory)?;

    let backend = OpenAiAgentBackend::new(OpenAiConfig::from_env()?)?;
    // One shared retry/timeout/cooldown policy for every provider, resolved from
    // the environment with built-in defaults when a variable is unset.
    let request_config = RequestConfig::from_env();
    eprintln!(
        "provider HTTP policy: timeout={}s, retries={}, backoff={}ms..{}s, cooldown={}s..{}s",
        request_config.timeout.as_secs(),
        request_config.max_retries,
        request_config.initial_backoff.as_millis(),
        request_config.max_retry_delay.as_secs(),
        request_config.cooldown.as_secs(),
        request_config.max_cooldown.as_secs(),
    );
    let providers: Vec<Box<dyn PaperSearcher>> = vec![
        Box::new(ArxivClient::new_with_config(&request_config)),
        Box::new(CrossrefClient::new_with_config(&request_config)),
        Box::new(SemanticScholarClient::new_with_config(&request_config)),
        Box::new(OpenAlexClient::new_with_config(&request_config)),
        Box::new(BioRxivClient::new_with_config(&request_config)),
    ];
    let finder = PaperFinder::new(providers);
    // ResearchJobService::new resolves the same variables; log the effective limits.
    let pipeline = PipelineConfig::from_env();
    eprintln!(
        "paper selection: at most {} reviewed papers, relevance threshold {}%",
        pipeline.max_reviewed, pipeline.min_relevance_percent
    );
    let store = Arc::new(SqliteJobStore::open(data_directory.join("jobs.sqlite"))?);
    // No worker survived the previous shutdown, so settle whatever it left behind.
    match store.recover_interrupted_jobs(INTERRUPTED_MESSAGE) {
        Ok(ids) if ids.is_empty() => {}
        Ok(ids) => eprintln!(
            "marked {} interrupted job(s) as failed: {}",
            ids.len(),
            ids.iter()
                .map(i64::to_string)
                .collect::<Vec<_>>()
                .join(", ")
        ),
        Err(error) => eprintln!("could not recover interrupted jobs: {error}"),
    }

    let fulltext_sources = fulltext_sources_from_env(&request_config);
    let jobs = Arc::new(ResearchJobService::with_fulltext_fallbacks(
        finder,
        PdfDownloader::new(),
        fulltext_sources,
        PdfParser::new(),
        backend,
        store,
        Arc::new(FilesystemArtifactStore::new(
            data_directory.join("artifacts"),
        )),
        paper_report::PdfCompiler::from_env(),
        pipeline,
    ));

    let listener = TcpListener::bind(bind_address).await?;
    eprintln!("paper-server listening on {}", listener.local_addr()?);
    serve(listener, jobs, ServerConfig::new(api_key)).await?;
    Ok(())
}

/// Full-text fallback sources, enabled by environment variables. Unpaywall
/// needs only a contact email; Elsevier needs an API key with institutional
/// entitlement (campus IP range or an explicit insttoken).
fn fulltext_sources_from_env(
    request_config: &RequestConfig,
) -> Vec<Arc<dyn paper_parsing::FullTextSource>> {
    let mut sources: Vec<Arc<dyn paper_parsing::FullTextSource>> = Vec::new();
    if let Ok(email) = env::var("PAPERS_UNPAYWALL_EMAIL") {
        let email = email.trim();
        if !email.is_empty() {
            eprintln!("full-text fallback: Unpaywall open-access lookup enabled");
            sources.push(Arc::new(UnpaywallSource::new(
                UnpaywallClient::new_with_config(email, request_config),
            )));
        }
    }
    if let Ok(api_key) = env::var("PAPERS_ELSEVIER_API_KEY") {
        let api_key = api_key.trim();
        if !api_key.is_empty() {
            let insttoken = env::var("PAPERS_ELSEVIER_INSTTOKEN")
                .ok()
                .map(|token| token.trim().to_string())
                .filter(|token| !token.is_empty());
            eprintln!(
                "full-text fallback: Elsevier ScienceDirect enabled (insttoken: {})",
                if insttoken.is_some() { "yes" } else { "no" }
            );
            sources.push(Arc::new(ElsevierSource::new(
                ElsevierClient::new_with_config(api_key, insttoken, request_config),
            )));
        }
    }
    sources
}

fn load_dotenv() -> Result<(), Box<dyn Error>> {
    match dotenvy::dotenv() {
        Ok(_) => Ok(()),
        Err(dotenvy::Error::Io(error)) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(Box::new(error)),
    }
}

fn required_env(name: &'static str) -> Result<String, Box<dyn Error>> {
    if let Ok(value) = env::var(name) {
        return Ok(value);
    }
    let file_variable = format!("{name}_FILE");
    if let Ok(path) = env::var(&file_variable) {
        return read_secret_file(&path)
            .map_err(|error| format!("could not read {file_variable} ({path}): {error}").into());
    }
    Err(format!("{name} or {file_variable} must be set in the environment or .env").into())
}

fn read_secret_file(path: &str) -> Result<String, std::io::Error> {
    std::fs::read_to_string(path).map(|value| value.trim_end_matches(['\r', '\n']).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_api_key_secret_file_and_strips_line_endings() {
        let path = env::temp_dir().join(format!(
            "findpapers-api-secret-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::write(&path, "papers-api-key\r\n").unwrap();

        let secret = read_secret_file(path.to_str().unwrap()).unwrap();

        std::fs::remove_file(path).unwrap();
        assert_eq!(secret, "papers-api-key");
    }
}
