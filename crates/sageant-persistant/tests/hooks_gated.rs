// SPDX-License-Identifier: MIT OR Apache-2.0
//! The test hooks (`*_for_test`) break a store on purpose, so a crate that merely depends on this one must not see them.
//! A downstream-style compile proves it: a tiny crate that depends on `sageant-persistant` by path, without the
//! `test-hooks` feature, cannot call a hook; with the feature it can; and a normal public function compiles either way.

use std::path::Path;
use std::process::Command;

/// `cargo check` a one-file crate that depends on this crate, with or without the feature, whose `main` is `body`.
fn check(name: &str, feature: bool, body: &str) -> (bool, String) {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("downstream-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    let here = env!("CARGO_MANIFEST_DIR").replace('\\', "/");
    let features = if feature {
        ", features = [\"test-hooks\"]"
    } else {
        ""
    };
    std::fs::write(
        dir.join("Cargo.toml"),
        format!(
            "[package]\nname = \"downstream\"\nversion = \"0.0.0\"\nedition = \"2024\"\n\n[workspace]\n\n\
             [dependencies]\nsageant-persistant = {{ path = \"{here}\"{features} }}\n\
             persistant = {{ version = \"0.30.21\", features = [\"registry-sqlite\", \"text-index\"] }}\n"
        ),
    )
    .unwrap();
    std::fs::write(dir.join("src/main.rs"), body).unwrap();
    let out = Command::new(env!("CARGO"))
        .arg("check")
        .arg("--manifest-path")
        .arg(dir.join("Cargo.toml"))
        .env(
            "CARGO_TARGET_DIR",
            Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("downstream-target-{name}")),
        )
        .output()
        .unwrap();
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

const USES_HOOK: &str = "fn main() {\n    let s = sageant_persistant::PersistStore::open(\"sqlite\", \
    &persistant::registry::Endpoint::Path(std::env::temp_dir().join(\"x.db\"))).unwrap();\n    \
    s.refuse_all_batches_for_test(true);\n}\n";
const USES_PUBLIC: &str = "fn main() {\n    let _ = sageant_persistant::PersistStore::open(\"sqlite\", \
    &persistant::registry::Endpoint::Path(std::env::temp_dir().join(\"x.db\")));\n}\n";

#[test]
fn a_normal_dependency_cannot_call_a_test_hook() {
    let (ok, stderr) = check("hook-off", false, USES_HOOK);
    assert!(
        !ok,
        "the hook must not be visible without the feature; the child cargo printed: {stderr}"
    );
    assert!(
        stderr.contains("refuse_all_batches_for_test"),
        "it must fail on the hook itself, not on something else: {stderr}"
    );
}

#[test]
fn control_a_normal_public_function_compiles_in_the_same_downstream_crate() {
    let (ok, stderr) = check("public-off", false, USES_PUBLIC);
    assert!(ok, "the downstream setup itself must compile: {stderr}");
}

#[test]
fn with_the_test_hooks_feature_the_hook_is_there() {
    let (ok, stderr) = check("hook-on", true, USES_HOOK);
    assert!(ok, "{stderr}");
}
