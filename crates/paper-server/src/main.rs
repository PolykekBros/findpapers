use paper_agent::{OpenAiAgentBackend, OpenAiConfig};
use paper_finder::{PaperFinder, PaperSearcher};
use paper_jobs::{FilesystemArtifactStore, ResearchJobService, SqliteJobStore};
use paper_parsing::{PdfDownloader, PdfParser};
use paper_providers::{
    ArxivClient, BioRxivClient, CrossrefClient, OpenAlexClient, SemanticScholarClient,
};
use paper_server::{ServerConfig, serve};
use std::{env, error::Error, io::ErrorKind, net::SocketAddr, path::PathBuf, sync::Arc};
use tokio::net::TcpListener;

const DEFAULT_BIND_ADDRESS: &str = "127.0.0.1:8080";
const DEFAULT_DATA_DIRECTORY: &str = "./data";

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
    let providers: Vec<Box<dyn PaperSearcher>> = vec![
        Box::new(ArxivClient::new()),
        Box::new(CrossrefClient::new()),
        Box::new(SemanticScholarClient::new()),
        Box::new(OpenAlexClient::new()),
        Box::new(BioRxivClient::new()),
    ];
    let finder = PaperFinder::new(providers);
    let jobs = Arc::new(ResearchJobService::new(
        finder,
        PdfDownloader::new(),
        PdfParser::new(),
        backend,
        Arc::new(SqliteJobStore::open(data_directory.join("jobs.sqlite"))?),
        Arc::new(FilesystemArtifactStore::new(
            data_directory.join("artifacts"),
        )),
    ));

    let listener = TcpListener::bind(bind_address).await?;
    eprintln!("paper-server listening on {}", listener.local_addr()?);
    serve(listener, jobs, ServerConfig::new(api_key)).await?;
    Ok(())
}

fn load_dotenv() -> Result<(), Box<dyn Error>> {
    match dotenvy::dotenv() {
        Ok(_) => Ok(()),
        Err(dotenvy::Error::Io(error)) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(Box::new(error)),
    }
}

fn required_env(name: &'static str) -> Result<String, Box<dyn Error>> {
    env::var(name).map_err(|_| format!("{name} must be set in the environment or .env").into())
}
