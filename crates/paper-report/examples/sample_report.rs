//! Writes a sample English report HTML for visual inspection:
//! `cargo run -p paper-report --example sample_report -- out.html`

use paper_models::{
    Evidence, EvidenceClaim, LiteratureSynthesis, Paper, PaperLink, PaperLinkRel, PaperReview,
    ResearchBrief, StudyType,
};
use paper_parsing::{PaperSection, ParsedPaper};
use paper_report::{build_report, render_html};
use paper_review::ReviewReport;

fn claim(statement: &str, quote: &str, confidence: u8) -> EvidenceClaim {
    EvidenceClaim {
        statement: statement.to_string(),
        evidence: vec![Evidence {
            paper_id: "arxiv:1".to_string(),
            section: Some("Results".to_string()),
            quote: quote.to_string(),
        }],
        confidence_percent: confidence,
        uncertainty: None,
    }
}

fn paper(id: &str, title: &str, authors: Vec<&str>, year: &str, doi: &str) -> ParsedPaper {
    ParsedPaper {
        paper: Paper {
            id: id.to_string(),
            title: title.to_string(),
            authors: authors.into_iter().map(str::to_string).collect(),
            summary: "Abstract.".to_string(),
            published: format!("{year}-05-01T00:00:00Z"),
            doi: Some(doi.to_string()),
            links: vec![PaperLink {
                rel: PaperLinkRel::Pdf,
                href: format!("https://example.org/{id}.pdf"),
                content_type: Some("application/pdf".to_string()),
                title: None,
            }],
        },
        text: "Grounded quote.".to_string(),
        sections: vec![PaperSection {
            title: "Results".to_string(),
            text: "Grounded quote.".to_string(),
        }],
        references: Vec::new(),
    }
}

fn review(id: &str, kind: StudyType, setup: &str, results: &str) -> PaperReview {
    PaperReview {
        paper_id: id.to_string(),
        summary: claim("Ion implantation study of corundum Ga2O3.", "Grounded quote.", 90),
        study_type: kind,
        conditions: vec![claim(setup, "Grounded quote.", 85)],
        methods: vec![claim(
            "Si+ implantation followed by rapid thermal annealing.",
            "Grounded quote.",
            80,
        )],
        findings: vec![claim(results, "Grounded quote.", 80)],
        limitations: vec![claim("Single dose studied.", "Grounded quote.", 60)],
        uncertainties: Vec::new(),
    }
}

fn main() {
    let papers = vec![
        paper(
            "arxiv:1",
            "Effect of Si ion implantation on the electrical conductivity of alpha-Ga2O3 epilayers",
            vec!["A. Ivanov", "B. Smith", "C. Chen", "D. Park", "E. Novak"],
            "2023",
            "10.1000/example1",
        ),
        paper(
            "arxiv:2",
            "Donor activation in Sn-implanted corundum Ga2O3 studied by Hall measurements and DFT",
            vec!["F. Muller", "G. Rossi"],
            "2024",
            "10.1000/example2",
        ),
    ];
    let report = ReviewReport {
        reviews: vec![
            review(
                "arxiv:1",
                StudyType::Experimental,
                "Si+ ions at 100 keV, doses 1e13-1e15 cm-2 into 1-micron alpha-Ga2O3 on sapphire; annealing at 800 C in O2 for 30 min; van der Pauw Hall and C-V profiling.",
                "Sheet resistance dropped by two orders of magnitude after annealing; activation efficiency reached 40% at 1e14 cm-2; deeper doses produced compensating defects that reduced mobility from 45 to 12 cm2/Vs.",
            ),
            review(
                "arxiv:2",
                StudyType::Both,
                "Sn+ implantation at 150 keV, 5e14 cm-2; anneals 700-950 C; Hall effect combined with hybrid-functional DFT of Sn donor levels.",
                "Sn behaves as a shallow donor with 30 meV activation energy; carrier density saturated near 2e18 cm-3; the model attributes saturation to Sn-vacancy complexes.",
            ),
        ],
        synthesis: LiteratureSynthesis {
            overview: "Both works show that post-implantation annealing activates group-IV donors in alpha-Ga2O3, while high doses introduce compensating defects that limit achievable conductivity.".to_string(),
            themes: vec![claim("Donor activation by annealing.", "Grounded quote.", 80)],
            agreements: vec![claim("Annealing above 700 C is required for activation.", "Grounded quote.", 75)],
            disagreements: Vec::new(),
            coverage_gaps: vec![claim("No p-type doping studies for alpha-Ga2O3 were found.", "Grounded quote.", 60)],
            uncertainties: vec!["Few studies isolate the corundum phase from beta-Ga2O3.".to_string()],
        },
        citations: Vec::new(),
        failures: Vec::new(),
    };
    let brief = ResearchBrief {
        objective: "How ion implantation changes the electrical properties of alpha-Ga2O3"
            .to_string(),
        search_tasks: Vec::new(),
        inclusion_criteria: Vec::new(),
        exclusion_criteria: Vec::new(),
        uncertainties: Vec::new(),
    };
    let view = build_report(&brief, &report, &papers, "2026-01-01T00:00:00Z".into());
    let out = std::env::args().nth(1).expect("output path");
    std::fs::write(&out, render_html(&view)).unwrap();
    println!("wrote {out}");
}
