use findpapers::{ArxivClient, PaperSearcher, SearchQuery};

#[tokio::main]
async fn main() -> Result<(), findpapers::Error> {
    let text = std::env::args().skip(1).collect::<Vec<_>>().join(" ");
    let text = if text.is_empty() {
        "electron".to_string()
    } else {
        text
    };

    let client = ArxivClient::new();
    let results = client
        .search(&SearchQuery::new(text).max_results(10))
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
