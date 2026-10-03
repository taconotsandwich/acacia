use acacia_validation::{ConfigurationIdentity, ConfigurationReachability};

use crate::cargo_inventory::{CargoInventory, InventoryKind, InventoryPackage, InventoryTarget};
use crate::cargo_selection::{
    cargo_command_selection, custom_harness_command_selection, enabled_features,
    target_selected_by, CargoSelectionCommand, CommandSelection,
};
use crate::verify::{EvidencePolicy, Step};

use super::target_class;

pub(super) fn feature_configurations(
    steps: &[Step],
    targets: &CargoInventory,
) -> Result<Vec<ConfigurationReachability>, String> {
    let mut configurations = Vec::new();
    for (package_name, package) in &targets.packages {
        for target in &package.targets {
            let reachable = steps
                .iter()
                .any(|step| step_reaches_target(step, package_name, package, target));
            if !target.required_features.is_empty() {
                let required = target
                    .required_features
                    .iter()
                    .cloned()
                    .collect::<Vec<_>>()
                    .join("+");
                configurations.push(configuration(
                    package_name,
                    target,
                    format!("required={required}"),
                    reachable,
                )?);
            }
            if let Some(predicate) = target.source_feature_gate.as_ref().filter(|predicate| {
                !predicate.is_implied_by_required_features(&target.required_features)
            }) {
                configurations.push(configuration(
                    package_name,
                    target,
                    format!("source={}", predicate.canonical()),
                    reachable,
                )?);
            }
        }
    }
    Ok(configurations)
}

fn configuration(
    package_name: &str,
    target: &InventoryTarget,
    feature_set: String,
    reachable: bool,
) -> Result<ConfigurationReachability, String> {
    let identity = ConfigurationIdentity::new(
        package_name,
        format!(
            "{}:{}:{}",
            target_class(&target.kind),
            target.target_kind,
            target.name
        ),
        feature_set,
    )
    .map_err(|error| error.to_string())?;
    Ok(ConfigurationReachability::new(identity, reachable))
}

fn step_reaches_target(
    step: &Step,
    package_name: &str,
    package: &InventoryPackage,
    target: &InventoryTarget,
) -> bool {
    if step.program != "cargo" {
        return false;
    }
    let args = step.args.as_slice();
    let Some(command) = args.first().and_then(|command| selection_command(command)) else {
        return false;
    };
    if has_source_override(args) {
        return false;
    }
    let selection = if command == CargoSelectionCommand::Test
        && policy_uses_custom_harness(&step.evidence_policy)
    {
        custom_harness_command_selection(args)
    } else {
        cargo_command_selection(command, args)
    };
    let Ok(selection) = selection else {
        return false;
    };
    exact_package(&selection).is_some_and(|selected| selected == package_name)
        && selection_reaches_target(command, &selection, target)
        && enabled_features(package_name, package, &selection.cargo)
            .is_ok_and(|active| target.feature_configuration_matches(&active))
}

fn policy_uses_custom_harness(policy: &EvidencePolicy) -> bool {
    match policy {
        EvidencePolicy::AcceptanceArtifact(_) => true,
        EvidencePolicy::RequiredCapability(required) => {
            policy_uses_custom_harness(&required.oracle)
        }
        EvidencePolicy::KaniProof
        | EvidencePolicy::MaintenanceCommand
        | EvidencePolicy::CompileOnly
        | EvidencePolicy::LibtestTarget(_)
        | EvidencePolicy::DotnetTestTarget(_)
        | EvidencePolicy::AcceptanceCatalog(_)
        | EvidencePolicy::ArtifactInspection(_) => false,
    }
}

pub(crate) fn exact_cargo_package(args: &[&str]) -> Result<Option<String>, String> {
    let args = cargo_args(args);
    if has_inexact_package_scope(args) {
        return Err(
            "Cargo coverage attribution rejects workspace or exclusion selection".to_owned(),
        );
    }
    if has_source_override(args) {
        return Err("Cargo coverage attribution rejects source or lockfile overrides".to_owned());
    }
    let Some(command) = args.first().and_then(|command| selection_command(command)) else {
        return Err("Cargo coverage attribution requires a modeled subcommand".to_owned());
    };
    let selection = cargo_command_selection(command, args)?;
    match exact_package(&selection) {
        Some(package) => Ok(Some(package.to_owned())),
        None if selection.cargo.packages.is_empty() => Ok(None),
        None => Err(format!(
            "Cargo coverage attribution requires one exact package, found {:?}",
            selection.cargo.packages
        )),
    }
}

fn selection_command(command: &str) -> Option<CargoSelectionCommand> {
    match command {
        "test" | "nextest" => Some(CargoSelectionCommand::Test),
        "check" => Some(CargoSelectionCommand::Check),
        "build" => Some(CargoSelectionCommand::Build),
        "clippy" => Some(CargoSelectionCommand::Clippy),
        _ => None,
    }
}

fn exact_package<'a>(selection: &'a CommandSelection<'a>) -> Option<&'a str> {
    let [package] = selection.cargo.packages.as_slice() else {
        return None;
    };
    Some(package)
}

fn selection_reaches_target(
    command: CargoSelectionCommand,
    selection: &CommandSelection<'_>,
    target: &InventoryTarget,
) -> bool {
    if selection.cargo.targets.is_empty() {
        return match command {
            CargoSelectionCommand::Test => target.tested_by_default && cargo_selectable(target),
            CargoSelectionCommand::Check
            | CargoSelectionCommand::Build
            | CargoSelectionCommand::Clippy => {
                matches!(target.kind, InventoryKind::Library | InventoryKind::Binary)
            }
        };
    }
    selection
        .cargo
        .targets
        .iter()
        .any(|selector| target_selected_by(selector, target))
}

fn cargo_selectable(target: &InventoryTarget) -> bool {
    !matches!(
        target.kind,
        InventoryKind::CustomBuild | InventoryKind::Unsupported(_)
    )
}

fn has_inexact_package_scope(args: &[&str]) -> bool {
    args.iter().any(|argument| {
        ["--workspace", "--all", "--exclude"].iter().any(|option| {
            *argument == *option
                || argument
                    .strip_prefix(option)
                    .is_some_and(|tail| tail.starts_with('='))
        })
    })
}

fn has_source_override(args: &[&str]) -> bool {
    args.iter().any(|argument| {
        ["--manifest-path", "--config", "--lockfile-path"]
            .iter()
            .any(|option| {
                *argument == *option
                    || argument
                        .strip_prefix(option)
                        .is_some_and(|tail| tail.starts_with('='))
            })
            || *argument == "-Z"
            || (argument.starts_with("-Z") && argument.len() > 2)
    })
}

pub(super) fn cargo_args<'a>(args: &'a [&'a str]) -> &'a [&'a str] {
    let end = args
        .iter()
        .position(|arg| *arg == "--")
        .unwrap_or(args.len());
    &args[..end]
}

#[cfg(test)]
#[path = "../../tests/formal/inventory/reachability/mod.rs"]
mod tests;
