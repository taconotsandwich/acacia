use std::collections::BTreeSet;

use super::CargoInventory;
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

pub(crate) fn breadth_packages(inventory: &CargoInventory) -> Result<BTreeSet<String>, String> {
    partition::breadth_packages(inventory)
}

fn valid_package(package: &str) -> bool {
    let canonical_prefix = package == "acacia"
        || package
            .strip_prefix("acacia-")
            .is_some_and(|suffix| !suffix.is_empty());
    canonical_prefix
        && package
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}
