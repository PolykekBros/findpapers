use crate::{RequestFuture, Requester};
use std::sync::{Arc, Mutex};
use url::Url;

#[derive(Clone, Debug)]
pub struct MockRequester {
    body: Arc<String>,
    urls: Arc<Mutex<Vec<Url>>>,
}

impl MockRequester {
    pub fn new(body: impl Into<String>) -> Self {
        Self {
            body: Arc::new(body.into()),
            urls: Arc::new(Mutex::new(Vec::new())),
        }
    }

    pub fn urls(&self) -> Vec<Url> {
        self.urls.lock().unwrap().clone()
    }
}

impl Requester for MockRequester {
    fn get<'a>(&'a self, url: &'a Url) -> RequestFuture<'a, String> {
        Box::pin(async move {
            self.urls.lock().unwrap().push(url.clone());
            Ok((*self.body).clone())
        })
    }

    fn get_bytes<'a>(&'a self, url: &'a Url) -> RequestFuture<'a, Vec<u8>> {
        Box::pin(async move {
            self.urls.lock().unwrap().push(url.clone());
            Ok(self.body.as_bytes().to_vec())
        })
    }
}
