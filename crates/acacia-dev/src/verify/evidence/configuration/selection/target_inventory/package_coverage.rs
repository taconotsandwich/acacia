use crate::cargo_inventory::CargoInventory;
use crate::verify::Step;

#[path = "package_coverage/breadth_steps.rs"]
mod breadth_steps;

#[path = "package_coverage/partition.rs"]
mod partition;

pub(crate) fn validate_package_coverage(
    inventory: &CargoInventory,
    steps: &[Step],
) -> Result<(), String> {
    let packages = partition::validate(inventory, steps)?;
    breadth_steps::validate(&packages, steps)
}
