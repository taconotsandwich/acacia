//! Every step holds the resources that what it runs and what it probes
//! share with other steps, so `--jobs` never runs two of them at once.

use std::collections::BTreeSet;

use super::*;

/// The resources a step must hold. Tags beyond these, such as
/// `project-play-build`, come from review, not from the command.
fn required_resources(step: &CatalogStep, lanes: usize) -> BTreeSet<&'static str> {
    let probes = |kinds: &[&str]| kinds.iter().any(|kind| step.needs_probe(kind));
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
            step.probes
                .iter()
                .any(|probe| probe.starts_with("gpu-adapter") || probe == "vulkan-av1-decoder")
                || requires("ACACIA_REQUIRE_GPU"),
        ),
        ("audio-device", probes(&["audio-output-device"])),
        ("ui-session", probes(&["linux-kde-gui", "macos-gui"])),
        (
            "target-device",
            probes(&["ios-device", "windows-device"]) || step.host == "android",
        ),
        ("runtime-wasm", names("target/acacia-dev/runtime-wasm32")),
        ("nostd-host", names("target/acacia-dev/nostd-host")),
        (
            "feature-coverage",
            lanes == 1 && step.program() == "cargo" && step.args().first() == Some(&"hack"),
        ),
    ];
    rules
        .into_iter()
        .filter(|(_, required)| *required)
        .map(|(name, _)| name)
        .collect()
}

fn missing_resources(steps: &[CatalogStep], lanes: usize) -> Vec<String> {
    steps
        .iter()
        .filter_map(|step| {
            let missing = required_resources(step, lanes)
                .into_iter()
                .filter(|name| !step.resources.iter().any(|held| held == *name))
                .collect::<Vec<_>>();
            (!missing.is_empty()).then(|| format!("{}: {}", step.id, missing.join(", ")))
        })
        .collect()
}

#[test]
fn every_step_holds_the_resources_it_shares() {
    let lanes = acacia_dev_support::positive_env_usize(
        "ACACIA_CHECK_JOBS",
        std::env::var_os("ACACIA_CHECK_JOBS").as_deref(),
        1,
    )
    .unwrap();
    let missing = missing_resources(&live_catalog_steps(), lanes);
    assert!(
        missing.is_empty(),
        "steps missing `resource=` tags:\n{}",
        missing.join("\n")
    );
}

#[test]
fn feature_checks_require_a_scheduler_resource_only_with_one_lane() {
    let mut step = catalog_step("feature-coverage.ecs", None, &["cargo", "hack", "check"]);
    assert_eq!(
        missing_resources(&[step.clone()], 1),
        ["feature-coverage.ecs: feature-coverage"]
    );
    for lanes in [2, 4] {
        assert!(missing_resources(&[step.clone()], lanes).is_empty());
    }
    step.resources = vec!["feature-coverage".to_owned()];
    assert!(missing_resources(&[step], 1).is_empty());
}

#[test]
fn a_step_that_shares_a_resource_without_holding_it_is_named() {
    let mut gpu = catalog_step("gpu.capture", Some("libtest"), &["cargo", "test"]);
    gpu.probes = vec!["gpu-adapter-hardware".to_owned()];
    let mut dotnet = catalog_step("fast.weaver", Some("dotnet"), &["dotnet", "test"]);
    dotnet.resources = vec!["dotnet-output".to_owned()];
    let mut ui = catalog_step("ui-mac.preflight", Some("libtest"), &["cargo", "test"]);
    ui.probes = vec!["macos-gui".to_owned()];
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
        missing_resources(&[gpu, dotnet, ui, wasm, rows, plain], 1),
        [
            "gpu.capture: gpu",
            "ui-mac.preflight: dotnet-output, ui-session",
            "isolation.web-reset: runtime-wasm",
            "feature-coverage.ecs: feature-coverage",
        ]
    );
}

#[test]
fn an_audio_output_step_requires_its_device_resource() {
    let mut device = catalog_step(
        "breadth.acacia-audio-device.device",
        Some("libtest"),
        &["cargo", "test"],
    );
    device.probes = vec!["audio-output-device".to_owned()];
    assert_eq!(
        missing_resources(std::slice::from_ref(&device), 1),
        ["breadth.acacia-audio-device.device: audio-device"]
    );

    device.resources = vec!["audio-device".to_owned()];
    assert!(missing_resources(&[device], 1).is_empty());
}
