use paper_models::Paper;
use paper_parsing::parse_elsevier_fulltext;

const XML: &str = include_str!("fixtures/elsevier_fulltext.xml");

fn paper() -> Paper {
    Paper {
        id: "doi:10.1016/j.example".to_string(),
        title: "Si implantation into alpha-Ga2O3".to_string(),
        authors: Vec::new(),
        summary: String::new(),
        published: String::new(),
        doi: Some("10.1016/j.example".to_string()),
        links: Vec::new(),
    }
}

#[test]
fn elsevier_xml_becomes_sections_and_numbered_references() {
    let parsed = parse_elsevier_fulltext(paper(), XML).unwrap();

    let titles: Vec<&str> = parsed.sections.iter().map(|s| s.title.as_str()).collect();
    assert_eq!(
        titles,
        vec!["Abstract", "1. Introduction", "2. Experimental", "3. Results"]
    );
    assert!(parsed.text.contains("Activation reached 40% after annealing."));
    assert!(parsed.text.contains("Si+ ions were implanted at 100 keV."));
    // Paragraphs inside one section stay separate lines.
    let introduction = &parsed.sections[1];
    assert!(introduction.text.contains("semiconductor.\nThe corundum phase"));

    assert_eq!(parsed.references.len(), 2);
    assert_eq!(parsed.references[0].label, "[1]");
    assert_eq!(parsed.references[0].text, "A. Author, J. Example 1 (2020) 1-10.");
    assert_eq!(
        parsed.references[1].text,
        "B. Writer, Another Journal 5 (2021) 20-30. Continued reference line."
    );
}

#[test]
fn empty_or_foreign_documents_are_rejected() {
    assert!(parse_elsevier_fulltext(paper(), "<full-text-retrieval-response/>").is_err());
    assert!(parse_elsevier_fulltext(paper(), "not xml at all").is_err());
}
