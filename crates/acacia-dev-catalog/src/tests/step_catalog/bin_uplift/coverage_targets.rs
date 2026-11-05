use super::*;

fn coverage(fixture: &Fixture, options: &[&str]) -> Effects {
    let command = ["cargo", "llvm-cov", "--no-report", "--package", "fixture"]
        .into_iter()
        .chain(options.iter().copied())
        .collect::<Vec<_>>();
    let effects = fixture.reader().step(&step("coverage", LINUX, &command));
    assert!(effects.errors.is_empty(), "{:?}", effects.errors);
    effects
}

fn writes(effects: &Effects, folder: &str) -> bool {
    effects
        .writes
        .iter()
        .any(|(slot, _)| slot.folder == folder && slot.bin == "tool")
}

fn writes_under(effects: &Effects, folder: &str) -> bool {
    effects
        .writes
        .iter()
        .any(|(slot, _)| slot.folder == folder && slot.bin == "tool" && slot.under)
}

#[test]
fn default_coverage_respects_opt_outs_and_required_features() {
    let mut fixture = fixture(
        "",
        "fn main() {}",
        &[
            (
                "acceptance",
                r#"fn main() { std::process::Command::new("target/debug/tool").status().unwrap(); }"#,
            ),
            (
                "gated",
                r#"#[test] fn builds() {
                    std::process::Command::new("cargo")
                        .args(["build", "-p", "fixture", "--target-dir", "target/gated"])
                        .status().unwrap();
                }"#,
            ),
            ("ordinary", "#[test] fn ordinary() {}"),
        ],
        None,
    );
    let package = fixture.inventory.packages.get_mut("fixture").unwrap();
    for target in &mut package.targets {
        if target.name == "acceptance" {
            target.kind = InventoryKind::CustomHarness;
            target.uses_libtest_harness = false;
            target.tested_by_default = false;
        } else if target.name == "gated" {
            target.required_features.insert("gated".to_owned());
        }
    }
    let default = coverage(&fixture, &[]);
    assert!(default.uses.is_empty(), "{:?}", default.uses);
    assert!(!writes_under(&default, "target/gated"));
    assert!(writes(&default, "target/llvm-cov-target/debug"));

    let enabled = coverage(&fixture, &["--features", "gated"]);
    assert!(writes_under(&enabled, "target/gated"));
    assert!(enabled.uses.is_empty());

    let explicit = coverage(&fixture, &["--test", "acceptance"]);
    assert!(
        explicit
            .uses
            .keys()
            .any(|slot| slot.folder == "target/debug" && slot.bin == "tool")
    );
}

#[test]
fn coverage_selectors_keep_only_real_dependency_bin_writes() {
    let mut fixture = fixture(
        "",
        "fn main() {}",
        &[("ordinary", "#[test] fn ordinary() {}")],
        None,
    );
    fixture
        .inventory
        .packages
        .get_mut("fixture")
        .unwrap()
        .targets
        .iter_mut()
        .find(|target| target.kind == InventoryKind::Binary)
        .unwrap()
        .required_features
        .insert("gated".to_owned());

    assert!(!writes(
        &coverage(&fixture, &[]),
        "target/llvm-cov-target/debug"
    ));
    assert!(writes(
        &coverage(&fixture, &["--features", "gated"]),
        "target/llvm-cov-target/debug"
    ));
    assert!(!writes(
        &coverage(&fixture, &["--lib", "--features", "gated"]),
        "target/llvm-cov-target/debug"
    ));
    assert!(writes(
        &coverage(&fixture, &["--test", "ordinary", "--features", "gated"]),
        "target/llvm-cov-target/debug"
    ));
}

#[test]
fn an_explicit_empty_coverage_package_has_no_effects_but_unknown_options_fail() {
    let fixture = fixture("", "fn main() {}", &[], None);
    for option in ["-p", "--package"] {
        let effects = fixture.reader().step(&step(
            "empty",
            LINUX,
            &["cargo", "llvm-cov", "--no-report", option, ""],
        ));
        assert!(effects.errors.is_empty(), "{:?}", effects.errors);
        assert!(effects.uses.is_empty() && effects.writes.is_empty() && effects.clears.is_empty());
    }
    let unknown = fixture.reader().step(&step(
        "unknown",
        LINUX,
        &["cargo", "llvm-cov", "--package", "fixture", "--unknown"],
    ));
    assert!(!unknown.errors.is_empty());
}
