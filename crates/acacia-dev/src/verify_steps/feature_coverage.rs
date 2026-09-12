use std::{sync::OnceLock, time::Duration};

use crate::{
    cargo_hack::matrix::{self, Check, Package, Target},
    verify::{CargoInventory, EvidencePolicy, HostPlatform, InventoryKind, Step, StepResource},
};

static GENERATED_STEPS: OnceLock<Result<Vec<Step>, String>> = OnceLock::new();

pub(crate) fn feature_coverage_steps() -> Vec<Step> {
    GENERATED_STEPS
        .get_or_init(|| {
            let root = crate::workspace_root()
                .map_err(|error| format!("locate Cargo workspace for feature coverage: {error}"))?;
            let inventory = CargoInventory::workspace(&root)?;
            generate_steps(&inventory)
        })
        .clone()
        .expect("Cargo workspace metadata could not generate feature coverage steps")
}

fn generate_steps(inventory: &CargoInventory) -> Result<Vec<Step>, String> {
    let mut steps = Vec::new();
    for (name, package) in &inventory.packages {
        let package = Package {
            name,
            features: &package.features,
            library: package
                .targets
                .iter()
                .any(|target| target.kind == InventoryKind::Library),
        };
        steps.extend(
            matrix::package_checks(&package)?
                .into_iter()
                .map(|check| feature_step(name, check)),
        );
    }
    Ok(steps)
}

fn feature_step(package: &str, check: Check) -> Step {
    let target = check.target.triple();
    let id = leak(format!(
        "feature-coverage.{}.{target}.{}",
        step_fragment(package),
        check.mode
    ));
    let name = leak(format!(
        "{package} {target} {} feature coverage",
        check.mode
    ));
    let step = Step::command(
        id,
        name,
        "cargo",
        check.args.into_iter().map(leak).collect(),
    )
    .with_evidence(EvidencePolicy::CompileOnly)
    .in_disposable_source()
    .with_env("CARGO_BUILD_JOBS", "2")
    .with_workspace_env("CARGO_TARGET_DIR", crate::cargo_hack::TARGET_DIR)
    .using_exclusive_resource(StepResource::FeatureCoverage)
    .with_timeout(Duration::from_secs(1_200));
    match check.target {
        Target::Linux => step.requiring_host(HostPlatform::LinuxX86_64),
        Target::Macos => step.requiring_host(HostPlatform::MacOsAarch64),
        Target::Windows | Target::Bare => step,
    }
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
