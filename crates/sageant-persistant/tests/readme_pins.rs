// SPDX-License-Identifier: MIT OR Apache-2.0
//! The dependency lines in the README must name the versions this crate has and uses, so they cannot drift when a
//! version moves (the `sageant-trust` README did once, and a trial of it found out).

/// The requirement a pin should state for `version`: `0.N` before 1.0 (the second number is the major then).
fn expected_pin(version: &str) -> String {
    let mut parts = version.split('.');
    let major = parts.next().unwrap();
    let minor = parts.next().unwrap();
    if major == "0" {
        format!("0.{minor}")
    } else {
        major.to_owned()
    }
}

fn read(name: &str) -> String {
    std::fs::read_to_string(format!("{}/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

#[test]
fn the_readme_pins_the_sageant_crates_at_this_version() {
    let readme = read("README.md");
    let want = expected_pin(env!("CARGO_PKG_VERSION"));
    for name in ["sageant", "sageant-persistant", "sageant-lexical"] {
        let line = format!("{name} = \"{want}\"");
        assert!(readme.contains(&line), "README should say `{line}`");
    }
}

#[test]
fn the_readme_pins_persistant_at_the_series_and_feature_the_crate_uses() {
    let readme = read("README.md");
    let manifest = read("Cargo.toml");
    let dep = manifest
        .lines()
        .find(|l| l.starts_with("persistant = "))
        .expect("Cargo.toml has a persistant dependency");
    let version = dep.split('"').nth(1).unwrap();
    let series = version.split('.').take(2).collect::<Vec<_>>().join(".");
    let line =
        format!("persistant = {{ version = \"{series}\", features = [\"registry-sqlite\"] }}");
    assert!(
        readme.contains(&line),
        "README should say `{line}` (Cargo.toml has `{dep}`)"
    );
}
