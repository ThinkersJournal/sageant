// SPDX-License-Identifier: MIT OR Apache-2.0
//! `easyants-card.toml` is the card the EasyAnts hub reads from this repository on every build
//! (`docs/CARD-FORMAT.md` there). These checks keep it true: the sentence fits, the example it names
//! exists, the lines it shows are at most 10 and are the whole program. `examples/hello.rs` is compiled
//! (and can be run with `cargo run --example hello`) by the ordinary test build.
use std::fs;

fn card() -> String {
    fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/easyants-card.toml")).unwrap()
}

fn field(card: &str, name: &str) -> String {
    let line = card
        .lines()
        .find(|l| l.starts_with(&format!("{name} = ")))
        .unwrap_or_else(|| panic!("no `{name}` in the card"));
    line.split_once(" = ").unwrap().1.trim().to_string()
}

#[test]
fn the_card_names_an_example_that_exists_and_shows_at_most_ten_lines() {
    let card = card();
    let path = field(&card, "example_path").trim_matches('"').to_string();
    assert!(
        path.starts_with("examples/") || path.starts_with("tests/"),
        "{path}"
    );
    let text = fs::read_to_string(format!("{}/{path}", env!("CARGO_MANIFEST_DIR"))).unwrap();
    let range: Vec<usize> = field(&card, "example_lines")
        .trim_matches(['[', ']'])
        .split(',')
        .map(|n| n.trim().parse().unwrap())
        .collect();
    let (first, last) = (range[0], range[1]);
    let all: Vec<&str> = text.lines().collect();
    assert!(
        first >= 1 && first <= last && last <= all.len(),
        "{range:?} of {}",
        all.len()
    );
    let shown = &all[first - 1..last];
    assert!(shown.len() <= 10, "{} lines", shown.len());
    assert!(!shown.join("\n").contains("<script"));
    // The range is the whole program: it starts at the imports and ends at the closing brace of main.
    assert!(shown[0].starts_with("use "), "{}", shown[0]);
    assert_eq!(*shown.last().unwrap(), "}");
}

#[test]
fn the_card_text_fits_the_hub_rules() {
    let card = card();
    assert_eq!(field(&card, "name"), "\"SageAnt\"");
    assert!(field(&card, "sentence").trim_matches('"').chars().count() <= 160);
    assert_eq!(field(&card, "status"), "\"ready\"");
    for url in ["install_url", "docs"] {
        assert!(field(&card, url).starts_with("\"https://"), "{url}");
    }
}

#[test]
fn the_example_the_card_shows_runs_and_its_assertions_hold() {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_owned());
    let status = std::process::Command::new(cargo)
        .args(["run", "--quiet", "--example", "hello"])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn the_card_does_not_call_the_store_durable_while_its_example_keeps_it_in_memory() {
    let card = card();
    let text =
        fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/hello.rs")).unwrap();
    assert!(
        text.contains("MemoryStore"),
        "the example changed; re-read the card"
    );
    assert!(
        text.contains("in memory"),
        "the example must say it is in memory"
    );
    assert!(
        !field(&card, "sentence").to_lowercase().contains("durable"),
        "the card sentence promises durability that the example does not show"
    );
    assert!(text.contains("a chunk is one stored note"));
}
