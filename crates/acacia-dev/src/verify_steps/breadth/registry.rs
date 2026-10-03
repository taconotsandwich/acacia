use std::sync::OnceLock;

use crate::{
    cargo_inventory::CargoInventory,
    cargo_selection::command_selection,
    rows::{breadth_rows, Capability, Row, RowKind},
    verify::{
        EvidencePolicy, LibtestSelection, LibtestSuite, RequiredCapabilityKind, Step, StepResource,
    },
};

static GENERATED_STEPS: OnceLock<Result<Vec<Step>, String>> = OnceLock::new();

impl Capability {
    const fn requirement(self) -> Option<RequiredCapabilityKind> {
        match self {
            Self::None | Self::DotnetToolchain => None,
            Self::GpuAdapter => Some(RequiredCapabilityKind::GpuAdapter),
            Self::AudioOutputDevice => Some(RequiredCapabilityKind::AudioOutputDevice),
            Self::MetalToolchain => Some(RequiredCapabilityKind::MetalToolchain),
        }
    }
}

pub(super) fn validate() -> Result<(), String> {
    cached_steps().as_ref().map(|_| ()).map_err(Clone::clone)
}

pub(super) fn steps() -> Result<Vec<Step>, String> {
    cached_steps().clone()
}

fn cached_steps() -> &'static Result<Vec<Step>, String> {
    GENERATED_STEPS.get_or_init(|| {
        let root = crate::workspace_root()
            .map_err(|error| format!("locate Cargo workspace for breadth generation: {error}"))?;
        let inventory = CargoInventory::workspace(&root)?;
        let rows = breadth_rows(&root, &inventory)?;
        generate_steps(&inventory, &rows)
    })
}

fn generate_steps(inventory: &CargoInventory, rows: &[Row]) -> Result<Vec<Step>, String> {
    let steps = rows
        .iter()
        .map(breadth_step)
        .collect::<Result<Vec<_>, _>>()?;
    inventory.validate_generated_breadth_steps(&steps)?;
    Ok(steps)
}

fn breadth_step(row: &Row) -> Result<Step, String> {
    let RowKind::Libtest(libtest) = &row.kind else {
        return Err(format!("breadth step `{}` must run libtest suites", row.id));
    };
    let command = command_selection(&row.args)
        .map_err(|error| format!("breadth step `{}`: {error}", row.id))?;
    if command.include_ignored {
        return Err(format!(
            "breadth step `{}` cannot use unmodeled include-ignored selection",
            row.id
        ));
    }
    let selection = LibtestSelection::new(command.filter, command.exact, command.ignored_only)
        .with_package_wide(libtest.package_wide);
    let suites = libtest
        .suites
        .iter()
        .map(|suite| LibtestSuite::new(suite.package, suite.target).with_lib_runner(suite.lib_runner))
        .collect::<Vec<_>>();
    let evidence = match libtest.capability.requirement() {
        Some(capability) => EvidencePolicy::required_libtest(capability, selection, suites),
        None => EvidencePolicy::libtest(selection, suites),
    };
    let step = super::row_step(row, evidence);
    Ok(if libtest.capability == Capability::DotnetToolchain {
        step.using_exclusive_resource(StepResource::DotnetOutput)
    } else {
        step
    })
}

#[cfg(test)]
#[path = "../../tests/verify_steps/breadth/registry/mod.rs"]
mod tests;
