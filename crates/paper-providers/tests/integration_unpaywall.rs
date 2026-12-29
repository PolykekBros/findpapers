use paper_providers::{MockRequester, UnpaywallClient};

const OA_FIXTURE: &str = include_str!("fixtures/unpaywall_oa.json");

#[tokio::test]
async fn finds_the_first_available_open_access_pdf() {
    let requester = MockRequester::new(OA_FIXTURE);
    let client = UnpaywallClient::with_requester(requester.clone(), "reader@university.example");
    let url = client
        .open_access_pdf_url("10.1234/oa")
        .await
        .unwrap()
        .expect("an OA PDF URL");
    assert_eq!(url, "https://repo.example.org/record/1/files/article.pdf");

    let requested = &requester.urls()[0];
    assert_eq!(requested.path(), "/v2/10.1234/oa");
    assert_eq!(
        requested
            .query_pairs()
            .find(|(key, _)| key == "email")
            .unwrap()
            .1,
        "reader@university.example"
    );
}

#[tokio::test]
async fn closed_articles_and_missing_dois_have_no_copy() {
    let client = UnpaywallClient::with_requester(
        MockRequester::new(r#"{"is_oa": false, "oa_locations": []}"#),
        "reader@university.example",
    );
    assert_eq!(client.open_access_pdf_url("10.1234/closed").await.unwrap(), None);
    assert_eq!(client.open_access_pdf_url("  ").await.unwrap(), None);
}

#[tokio::test]
async fn doi_urls_are_normalized_before_lookup() {
    let requester = MockRequester::new(OA_FIXTURE);
    let client = UnpaywallClient::with_requester(requester.clone(), "reader@university.example");
    client
        .open_access_pdf_url("https://doi.org/10.1234/oa")
        .await
        .unwrap();
    assert_eq!(requester.urls()[0].path(), "/v2/10.1234/oa");
}
