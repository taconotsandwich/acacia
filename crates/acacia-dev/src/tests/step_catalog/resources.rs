//! Every step holds the resources that what it runs and what it probes
//! share with other steps, so `--jobs` never runs two of them at once.

use std::collections::BTreeSet;

use super::*;

/// The resources a step must hold. Tags beyond these, such as
/// `project-play-build`, come from review, not from the command.
fn required_resources(step: &CatalogStep) -> BTreeSet<&'static str> {
    let probe = step.probe.as_deref().unwrap_or_default();
    let requires = |name: &str| step.env.get(name) == Some(&EnvValue::Literal("1".to_owned()));
    let names = |folder: &str| {
        step.command_words()
            .iter()
            .any(|word| word.contains(folder))
    };
    let rules = [
        (
            "dotnet-output",
            step.program() == "dotnet" || requires("ACACIA_REQUIRE_DOTNET"),
        ),
        (
            "gpu",
            probe.starts_with("gpu-adapter") || requires("ACACIA_REQUIRE_GPU"),
        ),
        ("ui-session", matches!(probe, "linux-kde-gui" | "macos-gui")),
        (
            "target-device",
            matches!(probe, "android-device" | "ios-device" | "windows-device"),
        ),
        ("runtime-wasm", names("target/acacia-dev/runtime-wasm32")),
        ("nostd-host", names("target/acacia-dev/nostd-host")),
        (
            "feature-coverage",
            step.program() == "cargo" && step.args().first() == Some(&"hack"),
        ),
    ];
    rules
        .into_iter()
        .filter(|(_, required)| *required)
        .map(|(name, _)| name)
        .collect()
}

fn missing_resources(steps: &[CatalogStep]) -> Vec<String> {
    steps
        .iter()
        .filter_map(|step| {
            let missing = required_resources(step)
                .into_iter()
                .filter(|name| !step.resources.iter().any(|held| held == name))
                .collect::<Vec<_>>();
            (!missing.is_empty()).then(|| format!("{}: {}", step.id, missing.join(", ")))
        })
        .collect()
}

#[test]
fn every_step_holds_the_resources_it_shares() {
    let missing = missing_resources(&live_catalog_steps());
    assert!(
        missing.is_empty(),
        "steps missing `resource=` tags:\n{}",
        missing.join("\n")
    );
}

#[test]
fn a_step_that_shares_a_resource_without_holding_it_is_named() {
    let mut gpu = catalog_step("gpu.capture", Some("libtest"), &["cargo", "test"]);
    gpu.probe = Some("gpu-adapter-hardware".to_owned());
    let mut dotnet = catalog_step("fast.weaver", Some("dotnet"), &["dotnet", "test"]);
    dotnet.resources = vec!["dotnet-output".to_owned()];
    let mut ui = catalog_step("ui-mac.preflight", Some("libtest"), &["cargo", "test"]);
    ui.probe = Some("macos-gui".to_owned());
    ui.env.insert(
        "ACACIA_REQUIRE_DOTNET".to_owned(),
        EnvValue::Literal("1".to_owned()),
    );
    let wasm = catalog_step(
        "isolation.web-reset",
        None,
        &["rm", "-f", "target/acacia-dev/runtime-wasm32/out.wasm"],
    );
    let rows = catalog_step("feature-coverage.ecs", None, &["cargo", "hack", "check"]);
    let plain = catalog_step("fast.rustfmt", None, &["cargo", "fmt", "--check"]);

    assert_eq!(
        missing_resources(&[gpu, dotnet, ui, wasm, rows, plain]),
        [
            "gpu.capture: gpu",
            "ui-mac.preflight: dotnet-output, ui-session",
            "isolation.web-reset: runtime-wasm",
            "feature-coverage.ecs: feature-coverage",
        ]
    );
}
