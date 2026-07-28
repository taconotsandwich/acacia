use std::time::Duration;

use super::{CargoTestTarget, EvidencePolicy, HostPlatform, Step, UiPlatform};

fn libtest_step(
    id: &'static str,
    name: &'static str,
    args: Vec<&'static str>,
    filter: Option<&'static str>,
    required_tests: Vec<&'static str>,
    minimum_executed: usize,
) -> Step {
    let package = option_value(&args, "-p")
        .or_else(|| option_value(&args, "--package"))
        .expect("verifier libtest steps must name one package");
    let target = if args.contains(&"--lib") {
        CargoTestTarget::Lib
    } else if let Some(name) = option_value(&args, "--test") {
        CargoTestTarget::IntegrationTest(name)
    } else if let Some(name) = option_value(&args, "--bin") {
        CargoTestTarget::Bin(name)
    } else {
        CargoTestTarget::Default
    };
    Step::command(id, name, "cargo", args).with_evidence(EvidencePolicy::libtest(
        package,
        target,
        filter,
        required_tests,
        minimum_executed,
    ))
}

fn required_libtest_step(
    id: &'static str,
    name: &'static str,
    args: Vec<&'static str>,
    capability: &'static str,
    filter: Option<&'static str>,
    required_tests: Vec<&'static str>,
    minimum_executed: usize,
) -> Step {
    let package = option_value(&args, "-p")
        .or_else(|| option_value(&args, "--package"))
        .expect("verifier libtest steps must name one package");
    let target = if args.contains(&"--lib") {
        CargoTestTarget::Lib
    } else if let Some(name) = option_value(&args, "--test") {
        CargoTestTarget::IntegrationTest(name)
    } else if let Some(name) = option_value(&args, "--bin") {
        CargoTestTarget::Bin(name)
    } else {
        CargoTestTarget::Default
    };
    let step =
        Step::command(id, name, "cargo", args).with_evidence(EvidencePolicy::required_libtest(
            capability,
            package,
            target,
            filter,
            required_tests,
            minimum_executed,
        ));
    if capability == "gpu-adapter" {
        step.with_env("ACACIA_REQUIRE_GPU", "1")
    } else {
        step
    }
}

fn required_ui_libtest_step(
    id: &'static str,
    name: &'static str,
    platform: UiPlatform,
    args: Vec<&'static str>,
    filter: Option<&'static str>,
    required_tests: Vec<&'static str>,
    minimum_executed: usize,
) -> Step {
    let capability = match platform {
        UiPlatform::LinuxKde => "linux-kde-gui",
        UiPlatform::MacOs => "macos-gui",
    };
    let package = option_value(&args, "-p")
        .or_else(|| option_value(&args, "--package"))
        .expect("verifier libtest steps must name one package");
    let target = if args.contains(&"--lib") {
        CargoTestTarget::Lib
    } else if let Some(name) = option_value(&args, "--test") {
        CargoTestTarget::IntegrationTest(name)
    } else if let Some(name) = option_value(&args, "--bin") {
        CargoTestTarget::Bin(name)
    } else {
        CargoTestTarget::Default
    };
    Step::ui(id, name, platform, "cargo", args).with_evidence(EvidencePolicy::required_libtest(
        capability,
        package,
        target,
        filter,
        required_tests,
        minimum_executed,
    ))
}

fn option_value(args: &[&'static str], option: &str) -> Option<&'static str> {
    args.windows(2)
        .find_map(|pair| (pair[0] == option).then_some(pair[1]))
}

include!("verify_steps/baseline.rs");
include!("verify_steps/coreclr.rs");
include!("verify_steps/editor.rs");
include!("verify_steps/platform.rs");
include!("verify_steps/isolation.rs");
include!("verify_steps/release.rs");
include!("verify_steps/quality.rs");
