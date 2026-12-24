// SPDX-License-Identifier: MIT OR Apache-2.0
//! The dependency lines in the README's "Add it" block must name the version this crate has, so they cannot drift
//! when the version moves (0.5.0 shipped a README that still said 0.4 until a trial of it found that).

/// The requirement a pin should state for `version`: `0.N` before 1.0 (the second number is the major then), `N` after.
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

#[test]
fn the_readme_pins_for_sageant_and_sageant_trust_match_this_version() {
    let readme =
        std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/README.md")).unwrap();
    let want = expected_pin(env!("CARGO_PKG_VERSION"));
    let mut seen = Vec::new();
    for line in readme.lines() {
        for name in ["sageant", "sageant-trust"] {
            let Some(rest) = line.strip_prefix(name) else {
                continue;
            };
            let Some(rest) = rest.trim_start().strip_prefix('=') else {
                continue;
            };
            let pin = rest
                .trim()
                .trim_start_matches('"')
                .split('"')
                .next()
                .unwrap();
            assert_eq!(pin, want, "README line `{line}` should pin {want}");
            seen.push(name);
        }
    }
    assert_eq!(
        seen,
        ["sageant", "sageant-trust"],
        "the Add it block lost a pin"
    );
}

#[test]
fn the_expected_pin_is_the_second_number_before_one_point_oh() {
    assert_eq!(expected_pin("0.5.0"), "0.5");
    assert_eq!(expected_pin("0.12.3"), "0.12");
    assert_eq!(expected_pin("1.4.0"), "1");
}

#[test]
fn the_readme_pin_for_epistemologicant_record_matches_cargo_toml() {
    let readme =
        std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/README.md")).unwrap();
    let manifest =
        std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml")).unwrap();
    let dep = manifest
        .lines()
        .find(|l| l.starts_with("epistemologicant-record = "))
        .expect("Cargo.toml has the dependency");
    let version = dep.split('"').nth(1).unwrap();
    let line = format!("epistemologicant-record = \"{version}\"");
    assert!(
        readme.lines().any(|l| l.starts_with(&line)),
        "README should say `{line}`"
    );
}
