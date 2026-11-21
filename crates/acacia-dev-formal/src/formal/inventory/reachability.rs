use std::collections::{BTreeMap, BTreeSet};

use acacia_validation::{ConfigurationIdentity, ConfigurationReachability};

use acacia_dev_catalog::cargo_inventory::{
    CargoInventory, FeaturePredicate, InventoryKind, InventoryTarget,
};
use acacia_dev_catalog::cargo_selection::{
    CargoSelectionCommand, CargoTargetSelector, CommandSelection, cargo_command_selection,
    custom_harness_command_selection, enabled_features, selects_custom_harness, target_selected_by,
    test_groups,
};
use acacia_dev_catalog::step_catalog::CatalogStep;

use super::target_class;

pub(super) fn feature_configurations(
    steps: &[CatalogStep],
    targets: &CargoInventory,
) -> Result<Vec<ConfigurationReachability>, String> {
    let reaches = steps
        .iter()
        .filter_map(|step| step_reach(step, targets))
        .collect::<Vec<_>>();
    let mut configurations = Vec::new();
    for (package_name, package) in &targets.packages {
        for target in &package.targets {
            let reachable = reaches
                .iter()
                .any(|reach| reach.reaches(package_name, target));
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
            let implied = |predicate: &FeaturePredicate| {
                predicate.is_implied_by_required_features(&target.required_features)
            };
            for group in test_groups(target) {
                // The required features build a group whose gates they
                // imply whenever they build the target.
                if group
                    .module
                    .is_none_or(|(_, module)| implied(&module.predicate))
                    && group.gate.is_none_or(implied)
                {
                    continue;
                }
                let reachable = reaches.iter().any(|reach| {
                    reach.runs_tests()
                        && reach.reaches(package_name, target)
                        && reach
                            .enabled
                            .get(package_name.as_str())
                            .is_some_and(|enabled| group.runs(&reach.selection, enabled))
                });
                let feature_set = group
                    .module
                    .map(|(name, module)| {
                        format!("module={name};source={}", module.predicate.canonical())
                    })
                    .into_iter()
                    .chain(group.gate.map(|gate| format!("test={}", gate.canonical())))
                    .collect::<Vec<_>>()
                    .join(";");
                configurations.push(configuration(package_name, target, feature_set, reachable)?);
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

/// What a cargo step builds or tests: its exact packages, the targets it
/// selects and the features it enables for each package.
struct StepReach<'a> {
    command: CargoSelectionCommand,
    selection: CommandSelection<'a>,
    enabled: BTreeMap<&'a str, BTreeSet<String>>,
}

impl StepReach<'_> {
    /// Whether it runs the tests it builds: check, build and clippy steps
    /// and `cargo test --no-run` only compile them.
    fn runs_tests(&self) -> bool {
        self.command == CargoSelectionCommand::Test
            && !self.selection.cargo.execution_flags.contains(&"--no-run")
    }

    fn reaches(&self, package_name: &str, target: &InventoryTarget) -> bool {
        selection_reaches_target(self.command, &self.selection, target)
            && self
                .enabled
                .get(package_name)
                .is_some_and(|enabled| target.feature_configuration_matches(enabled))
    }
}

/// What `step` reaches, unless it is not a cargo command on an exact
/// workspace package selection of its own sources.
fn step_reach<'a>(step: &'a CatalogStep, targets: &CargoInventory) -> Option<StepReach<'a>> {
    if step.program() != "cargo" {
        return None;
    }
    let args = step.args();
    let fixture_args = fixture_build_args(&args);
    let args = fixture_args.as_deref().unwrap_or(&args);
    let command = args
        .first()
        .and_then(|command| selection_command(command))?;
    if has_source_override(args) {
        return None;
    }
    let selection =
        if command == CargoSelectionCommand::Test && selects_custom_harness(targets, args) {
            custom_harness_command_selection(args)
        } else {
            cargo_command_selection(command, args)
        }
        .ok()?;
    if selection.cargo.packages.is_empty()
        || selection.cargo.workspace
        || selection.cargo.all_packages
        || !selection.cargo.excludes.is_empty()
    {
        return None;
    }
    let enabled = selection
        .cargo
        .packages
        .iter()
        .map(|&package| {
            Some((
                package,
                enabled_features(package, targets.packages.get(package)?, &selection.cargo).ok()?,
            ))
        })
        .collect::<Option<BTreeMap<_, _>>>()?;
    Some(StepReach {
        command,
        selection,
        enabled,
    })
}

/// A known fixture command runs the build from its canonical runtime row.
/// Unknown commands and source overrides cannot claim a configuration lease.
fn fixture_build_args(args: &[&str]) -> Option<Vec<&'static str>> {
    if args.first().copied() != Some("run") || has_source_override(args) {
        return None;
    }
    let split = args.iter().position(|word| *word == "--")?;
    let ["fixture", name] = args.get(split + 1..)? else {
        return None;
    };
    let mut outer = args[..split].to_vec();
    outer[0] = "build";
    let selection = cargo_command_selection(CargoSelectionCommand::Build, &outer).ok()?;
    let cargo = &selection.cargo;
    if cargo.packages != ["acacia-dev-fixtures"]
        || cargo.workspace
        || cargo.all_packages
        || !cargo.excludes.is_empty()
        || !matches!(
            cargo.targets.as_slice(),
            [] | [CargoTargetSelector::Bin("acacia-dev-fixtures")]
        )
    {
        return None;
    }
    Some(acacia_dev_fixtures::fixtures::Fixture::named(name)?.build_args())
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

#[cfg(test)]
#[path = "../../tests/formal/inventory/reachability/mod.rs"]
mod tests;
