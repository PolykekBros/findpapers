use anyhow::Result;
use findpapers::{ArxivSearcher, QueryBuilder};

#[tokio::main]
async fn main() -> Result<()> {
    let query = QueryBuilder::default()
        .search("[happiness] AND ([joy] OR [peace of mind]) AND NOT [stressful]")
        .max(4)
        .build();
    let response = ArxivSearcher::new(query).run().await?;
    println!("{response:?}");
    let text = response.text().await?;
    println!("{text:?}");
    Ok(())
}
