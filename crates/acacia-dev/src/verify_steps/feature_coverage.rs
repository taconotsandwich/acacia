use std::sync::OnceLock;

use crate::{
    cargo_inventory::CargoInventory,
    rows::{feature_coverage_rows, Row},
    verify::{EvidencePolicy, Step, StepResource},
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
    Ok(feature_coverage_rows(inventory)?
        .iter()
        .map(feature_step)
        .collect())
}

fn feature_step(row: &Row) -> Step {
    super::row_step(row, EvidencePolicy::CompileOnly)
        .in_disposable_source()
        .with_workspace_env("CARGO_TARGET_DIR", crate::cargo_hack::TARGET_DIR)
        .using_exclusive_resource(StepResource::FeatureCoverage)
}

#[cfg(test)]
#[path = "../tests/verify_steps/feature_coverage/mod.rs"]
mod tests;
