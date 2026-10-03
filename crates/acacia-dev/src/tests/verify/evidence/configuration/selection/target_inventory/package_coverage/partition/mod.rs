use super::*;
use crate::cargo_target::CargoTestTarget;
use crate::verify::{EvidencePolicy, LibtestSelection, LibtestSuite};

fn packages(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

/// A package-wide `cargo test` step for `package`, claiming the bin target the
/// fixtures below name: `acacia-editor-mcp` is bin-only, so a lib suite here
/// would claim a target its named step could never execute.
fn libtest_step(id: &'static str, package: &'static str) -> Step {
    Step::command(id, "fixture", "cargo", vec!["test", "-p", package]).with_evidence(
        EvidencePolicy::libtest(
            LibtestSelection::new(None, false, false).with_package_wide(true),
            vec![LibtestSuite::new(package, CargoTestTarget::Bin(package))],
        ),
    )
}

#[test]
fn named_step_coverage_requires_an_executing_cargo_test_step() {
    let named = packages(&["acacia-editor-mcp"]);
    let error = validate_named_step_execution(&named, &[]).unwrap_err();
    assert!(error.contains("acacia-editor-mcp"), "{error}");

    let breadth = libtest_step("breadth.acacia-editor-mcp", "acacia-editor-mcp");
    let error = validate_named_step_execution(&named, &[breadth]).unwrap_err();
    assert!(
        error.contains("no named non-breadth cargo test step executes"),
        "{error}"
    );

    let compile_only = Step::command(
        "fast.editor-mcp-check",
        "fixture",
        "cargo",
        vec!["test", "-p", "acacia-editor-mcp", "--no-run"],
    )
    .with_evidence(EvidencePolicy::CompileOnly);
    let error = validate_named_step_execution(&named, &[compile_only]).unwrap_err();
    assert!(error.contains("acacia-editor-mcp"), "{error}");

    let executing = libtest_step("fast.editor-mcp-tests", "acacia-editor-mcp");
    validate_named_step_execution(&named, &[executing]).unwrap();
}
