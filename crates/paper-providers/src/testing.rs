use crate::{RequestFuture, Requester};
use std::{
    sync::{Arc, Mutex},
    time::Instant,
};
use url::Url;

#[derive(Clone, Debug)]
pub struct MockRequester {
    body: Arc<String>,
    urls: Arc<Mutex<Vec<Url>>>,
    request_times: Arc<Mutex<Vec<Instant>>>,
}

impl MockRequester {
    pub fn new(body: impl Into<String>) -> Self {
        Self {
            body: Arc::new(body.into()),
            urls: Arc::new(Mutex::new(Vec::new())),
            request_times: Arc::new(Mutex::new(Vec::new())),
        }
    }

    pub fn urls(&self) -> Vec<Url> {
        self.urls.lock().unwrap().clone()
    }

    pub fn request_times(&self) -> Vec<Instant> {
        self.request_times.lock().unwrap().clone()
    }
}

impl Requester for MockRequester {
    fn get<'a>(&'a self, url: &'a Url) -> RequestFuture<'a, String> {
        Box::pin(async move {
            self.urls.lock().unwrap().push(url.clone());
            self.request_times.lock().unwrap().push(Instant::now());
            Ok((*self.body).clone())
        })
    }
}
