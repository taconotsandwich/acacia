use std::{sync::OnceLock, time::Duration};

use crate::verify::{CargoInventory, EvidencePolicy, HostPlatform, Step, StepResource};

static GENERATED_STEPS: OnceLock<Result<Vec<Step>, String>> = OnceLock::new();

pub(crate) fn feature_coverage_steps() -> Vec<Step> {
    cached_steps()
        .clone()
        .expect("Cargo workspace metadata could not generate feature coverage steps")
}

fn cached_steps() -> &'static Result<Vec<Step>, String> {
    GENERATED_STEPS.get_or_init(|| {
        let root = crate::workspace_root()
            .map_err(|error| format!("locate Cargo workspace for feature coverage: {error}"))?;
        let inventory = CargoInventory::workspace(&root)?;
        Ok(generate_steps(&inventory))
    })
}

fn generate_steps(inventory: &CargoInventory) -> Vec<Step> {
    let mut steps = Vec::new();
    for (package_name, package) in &inventory.packages {
        if package.features.is_empty() {
            continue;
        }
        steps.push(feature_step(package_name, None));
        steps.extend(
            package
                .features
                .keys()
                .map(|feature| feature_step(package_name, Some(feature))),
        );
    }
    steps
}

fn feature_step(package_name: &str, feature: Option<&str>) -> Step {
    let package_fragment = step_fragment(package_name);
    let package_name = leak(package_name.to_owned());
    let (id, name, feature) = match feature {
        Some(feature) => {
            let feature = leak(feature.to_owned());
            (
                leak(format!(
                    "feature-coverage.{package_fragment}.feature.{}",
                    step_fragment(feature)
                )),
                leak(format!("{package_name} `{feature}` feature coverage")),
                Some(feature),
            )
        }
        None => (
            leak(format!("feature-coverage.{package_fragment}.none")),
            leak(format!("{package_name} featureless coverage")),
            None,
        ),
    };
    let mut args = vec![
        "check",
        "--locked",
        "--all-targets",
        "-p",
        package_name,
        "--no-default-features",
    ];
    if let Some(feature) = feature {
        args.extend(["--features", feature]);
    }
    let step = Step::command(id, name, "cargo", args)
        .with_evidence(EvidencePolicy::CompileOnly)
        .with_env("CARGO_BUILD_JOBS", "4")
        .using_exclusive_resource(StepResource::FeatureCoverage)
        .with_timeout(Duration::from_secs(1_200));
    if reaches_editor_closure(package_name, feature) {
        step.requiring_host(HostPlatform::UnixDesktop)
    } else {
        step
    }
}

// The editor closure only builds on unix desktops. A plain command step would
// be scheduled on every host, so checking an editor package (or acacia-cli with
// a feature that pulls the editor in) has to carry the same host scope as the
// handwritten editor steps.
fn reaches_editor_closure(package_name: &str, feature: Option<&str>) -> bool {
    crate::warnings::EDITOR_PACKAGES.contains(&package_name)
        || (package_name == "acacia-cli"
            && feature.is_some_and(|feature| matches!(feature, "editor" | "full")))
}

fn step_fragment(value: &str) -> String {
    let mut fragment = String::new();
    for byte in value.bytes() {
        if byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-' {
            fragment.push(char::from(byte));
        } else {
            fragment.push('_');
            fragment.push_str(&format!("{byte:02x}"));
        }
    }
    fragment
}

fn leak(value: String) -> &'static str {
    Box::leak(value.into_boxed_str())
}

#[cfg(test)]
#[path = "../tests/verify_steps/feature_coverage/mod.rs"]
mod tests;
