use anyhow::Result;

const API_URL: &str = "https://export.arxiv.org/api/query";

#[derive(Debug, Default)]
pub struct Query {
    search: Option<String>,
    start: Option<usize>,
    max: Option<usize>,
}

#[derive(Debug, Default)]
pub struct QueryBuilder {
    search: Option<String>,
    start: Option<usize>,
    max: Option<usize>,
}

impl QueryBuilder {
    pub fn search(&mut self, search: &str) -> &mut Self {
        self.search = Some(search.to_string());
        self
    }

    pub fn start(&mut self, start: usize) -> &mut Self {
        self.start = Some(start);
        self
    }

    pub fn max(&mut self, max: usize) -> &mut Self {
        self.max = Some(max);
        self
    }

    pub fn build(&mut self) -> Query {
        Query {
            search: self.search.take(),
            start: self.start,
            max: self.max,
        }
    }
}

pub struct ArxivSearcher {
    query: Query,
}

impl ArxivSearcher {
    pub fn new(query: Query) -> Self {
        Self { query }
    }

    pub async fn run(&self) -> Result<reqwest::Response> {
        // let url = format!("{API_URL}?search_query={}?start={}?max_results={}", self.query.)
        let mut s = API_URL.to_string();
        if let Some(search) = self.query.search.clone() {
            s.push_str(format!("?search_query={search}").as_str());
        }
        if let Some(start) = self.query.start {
            s.push_str(format!("?start={start}").as_str());
        }
        if let Some(max) = self.query.max {
            s.push_str(format!("?max_results={max}").as_str());
        }
        Ok(reqwest::get(s).await?)
    }
}
