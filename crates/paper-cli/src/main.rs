use paper_finder::{PaperSearcher, SearchQuery};
use paper_jobs::{JobRecord, JobStatus};
use paper_parsing::{PaperDownloader, PdfDownloader};
use paper_providers::ArxivClient;
use serde::Deserialize;
use std::{error::Error, path::PathBuf, time::Duration};
use tokio::io::AsyncWriteExt;

#[derive(Deserialize)]
struct SubmittedJob {
    id: i64,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    if args.is_empty() {
        return search("electron").await;
    }

    match args[0].as_str() {
        "help" | "--help" | "-h" => {
            print_usage();
            Ok(())
        }
        "search" => {
            let query = join_args(&args[1..]);
            if query.is_empty() {
                return Err("search requires a query".into());
            }
            search(&query).await
        }
        "download" => {
            let (query, output) = parse_output_option(&args[1..])?;
            if query.is_empty() {
                return Err("download requires a search query".into());
            }
            download(&query, output).await
        }
        "research" => {
            let (prompt, model) = parse_model_option(&args[1..])?;
            if prompt.is_empty() {
                return Err("research requires a prompt".into());
            }
            research(&prompt, model.as_deref()).await
        }
        _ => search(&join_args(&args)).await,
    }
}

async fn search(query: &str) -> Result<(), Box<dyn Error>> {
    let client = ArxivClient::new();
    let results = client
        .search(&SearchQuery::new(query).max_results(10))
        .await?;

    println!(
        "Found {} of {} results",
        results.papers.len(),
        results.total_results
    );
    for paper in results.papers {
        println!("{}\n  {}\n", paper.title, paper.id);
    }
    Ok(())
}

async fn download(query: &str, output: Option<PathBuf>) -> Result<(), Box<dyn Error>> {
    let results = ArxivClient::new()
        .search(&SearchQuery::new(query).max_results(1))
        .await?;
    let paper = results
        .papers
        .into_iter()
        .next()
        .ok_or("no matching paper was found")?;
    let destination = output.unwrap_or_else(|| default_pdf_path(&paper.id));
    let pdf = PdfDownloader::new().download(&paper).await?;
    let mut file = tokio::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&destination)
        .await?;
    file.write_all(&pdf).await?;
    println!("Downloaded {} to {}", paper.title, destination.display());
    Ok(())
}

async fn research(prompt: &str, model: Option<&str>) -> Result<(), Box<dyn Error>> {
    let base_url = std::env::var("PAPERS_SERVER_URL")
        .map_err(|_| "PAPERS_SERVER_URL must point to a paper-server instance")?;
    let api_key = std::env::var("PAPERS_API_KEY")
        .map_err(|_| "PAPERS_API_KEY must contain the bearer token")?;
    let base_url = base_url.trim_end_matches('/');
    let http = reqwest::Client::new();
    let create_response = http
        .post(format!("{base_url}/jobs"))
        .bearer_auth(&api_key)
        .json(&match model {
            Some(model) => serde_json::json!({ "prompt": prompt, "model": model }),
            None => serde_json::json!({ "prompt": prompt }),
        })
        .send()
        .await?
        .error_for_status()?;
    let submitted: SubmittedJob = create_response.json().await?;
    println!("Research job {} started", submitted.id);

    let mut last_sequence = 0;
    loop {
        let job: JobRecord = http
            .get(format!("{base_url}/jobs/{}", submitted.id))
            .bearer_auth(&api_key)
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        let last_seen = last_sequence;
        for event in job.events.iter().filter(|event| event.sequence > last_seen) {
            let stage = event
                .stage
                .map(|stage| format!("{stage:?}"))
                .unwrap_or_else(|| "job".to_string());
            eprintln!("[{stage}] {}", event.message);
            last_sequence = event.sequence;
        }
        if is_terminal(job.status) {
            println!("{}", serde_json::to_string_pretty(&job)?);
            if job.status == JobStatus::Failed {
                let failure = job.failures.first().map(|failure| failure.message.as_str());
                return Err(job
                    .error
                    .as_deref()
                    .or(failure)
                    .unwrap_or("research job failed")
                    .to_string()
                    .into());
            }
            return Ok(());
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

fn parse_output_option(args: &[String]) -> Result<(String, Option<PathBuf>), Box<dyn Error>> {
    let mut query = Vec::new();
    let mut output = None;
    let mut index = 0;
    while index < args.len() {
        if args[index] == "--output" {
            let value = args.get(index + 1).ok_or("--output requires a file path")?;
            output = Some(PathBuf::from(value));
            index += 2;
        } else {
            query.push(args[index].as_str());
            index += 1;
        }
    }
    Ok((query.join(" "), output))
}

fn parse_model_option(args: &[String]) -> Result<(String, Option<String>), Box<dyn Error>> {
    let mut prompt = Vec::new();
    let mut model = None;
    let mut index = 0;
    while index < args.len() {
        if args[index] == "--model" {
            let value = args.get(index + 1).ok_or("--model requires a model name")?;
            if value.trim().is_empty() || value.trim() != value {
                return Err("--model must not be empty or contain surrounding whitespace".into());
            }
            model = Some(value.clone());
            index += 2;
        } else {
            prompt.push(args[index].as_str());
            index += 1;
        }
    }
    Ok((prompt.join(" ").trim().to_string(), model))
}

fn default_pdf_path(paper_id: &str) -> PathBuf {
    let id = paper_id.rsplit('/').next().unwrap_or(paper_id);
    let safe_name = id
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.') {
                character
            } else {
                '_'
            }
        })
        .collect::<String>();
    let safe_name = if safe_name.is_empty() {
        "paper"
    } else {
        &safe_name
    };
    PathBuf::from(format!("{safe_name}.pdf"))
}

fn join_args(args: &[String]) -> String {
    args.join(" ").trim().to_string()
}

fn is_terminal(status: JobStatus) -> bool {
    matches!(
        status,
        JobStatus::Completed | JobStatus::Partial | JobStatus::Failed | JobStatus::Cancelled
    )
}

fn print_usage() {
    println!(
        "Usage:\n  findpapers [search] <query>\n  findpapers download <query> [--output <file.pdf>]\n  findpapers research <prompt> [--model <model-id>]\n\nResearch requires PAPERS_SERVER_URL and PAPERS_API_KEY. The optional model overrides the server default."
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_download_path_uses_safe_provider_identifier() {
        assert_eq!(
            default_pdf_path("https://arxiv.org/abs/2501.12345v1"),
            PathBuf::from("2501.12345v1.pdf")
        );
        assert_eq!(default_pdf_path("../../paper"), PathBuf::from("paper.pdf"));
    }

    #[test]
    fn parses_download_output_without_consuming_query_words() {
        let args = ["deep", "learning", "--output", "saved.pdf"].map(str::to_string);
        let (query, output) = parse_output_option(&args).unwrap();
        assert_eq!(query, "deep learning");
        assert_eq!(output, Some(PathBuf::from("saved.pdf")));
    }

    #[test]
    fn parses_research_model_without_consuming_prompt_words() {
        let args = ["review", "--model", "openai/gpt-4.1", "recent papers"].map(str::to_string);
        let (prompt, model) = parse_model_option(&args).unwrap();
        assert_eq!(prompt, "review recent papers");
        assert_eq!(model.as_deref(), Some("openai/gpt-4.1"));
    }
}
