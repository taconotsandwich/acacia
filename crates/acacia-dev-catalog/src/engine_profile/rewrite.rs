//! Rewriting cargo commands of scoped hosts under a narrow engine profile.

use std::{collections::BTreeSet, path::Path};

use acacia_engine_packages::{ResolvedEnginePackages, scoped_cargo_features};

use crate::{
    cargo_inventory::{CargoInventory, InventoryPackage},
    cargo_selection::{
        CargoCommandSelection, CargoSelectionCommand, CargoTargetSelector, ResolvedTargetSelection,
        cargo_command_selection, default_executing_targets, enabled_features, resolved_target,
    },
    step_catalog::CatalogStep,
};

use super::{
    EngineProfileError, FULL_ONLY_REASON, OUTSIDE_PROFILE_REASON, dotnet_tests::DotnetTests, is_full_profile,
    packages_enabled_on_host, scoped_host_context,
};

/// The wrapper that runs its command with the Android NDK's compilers.
const ANDROID_NDK: &str = ".config/just/android-ndk";

/// Result of applying a narrow engine profile to one step or row.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RewriteOutcome {
    Unchanged,
    Rewritten {
        command: Vec<String>,
        lines: Vec<Vec<String>>,
    },
    LeftOut(String),
}

/// Applies `profile` to every step in `steps`, read from the workspace at
/// `root`, when `profile` is narrower than `full`.
pub fn apply_to_steps(
    steps: &mut [CatalogStep],
    root: &Path,
    inventory: &CargoInventory,
    profile: &ResolvedEnginePackages,
) -> Result<(), EngineProfileError> {
    if is_full_profile(profile) {
        return Ok(());
    }
    let mut dotnet_tests = DotnetTests::new(root);
    for step in steps {
        match rewrite_step(step, inventory, profile) {
            RewriteOutcome::Unchanged => {
                if dotnet_tests.outside(step, profile)? {
                    step.left_out_reason = Some(OUTSIDE_PROFILE_REASON.to_owned());
                }
            }
            RewriteOutcome::Rewritten { command, lines } => {
                step.command = command;
                step.lines = lines;
                step.rewritten = true;
            }
            RewriteOutcome::LeftOut(reason) => {
                step.left_out_reason = Some(reason);
            }
        }
    }
    Ok(())
}

/// Rewrites `step` for `profile`, or marks it left out when `profile` excludes it.
pub fn rewrite_step(
    step: &CatalogStep,
    inventory: &CargoInventory,
    profile: &ResolvedEnginePackages,
) -> RewriteOutcome {
    if is_full_profile(profile) {
        return RewriteOutcome::Unchanged;
    }
    if step.profile_full {
        return RewriteOutcome::LeftOut(FULL_ONLY_REASON.to_owned());
    }
    if step.id.starts_with("feature-coverage.") {
        return RewriteOutcome::Unchanged;
    }
    if let Some(reason) = play_child_lacks(step, profile) {
        return RewriteOutcome::LeftOut(reason);
    }
    if dotnet_packages_outside(step, profile) {
        return RewriteOutcome::LeftOut(OUTSIDE_PROFILE_REASON.to_owned());
    }
    match rewrite_cargo_command(&step.command, inventory, profile) {
        CommandOutcome::Unchanged => RewriteOutcome::Unchanged,
        CommandOutcome::LeftOut(reason) => RewriteOutcome::LeftOut(reason),
        CommandOutcome::Rewritten(command) => {
            let lines = replace_tool_line(&step.lines, &step.command, &command);
            RewriteOutcome::Rewritten { command, lines }
        }
    }
}

/// The reason `step` is left out when the staged Play child of `profile` lacks
/// an engine package that the projects its tests play need.
fn play_child_lacks(step: &CatalogStep, profile: &ResolvedEnginePackages) -> Option<String> {
    let lacks = step.play_packages.iter().map(String::as_str);
    let lacks = lacks.filter(|id| !profile.contains(id)).collect::<Vec<_>>();
    (!lacks.is_empty()).then(|| format!("{OUTSIDE_PROFILE_REASON}: its Play child lacks {}", lacks.join(" ")))
}

/// Whether `step` builds C# and names an engine package `profile` does not
/// enable: the managed sources it compiles are not in that profile's build.
fn dotnet_packages_outside(step: &CatalogStep, profile: &ResolvedEnginePackages) -> bool {
    step.needs.iter().any(|need| need == "dotnet")
        && step.packages.iter().any(|id| id != "every" && !profile.contains(id))
}

/// Rewrites a generated row's command for `profile`, leaving `feature-coverage`
/// rows unchanged.
pub fn rewrite_row_command(
    id: &str,
    command: &[String],
    inventory: &CargoInventory,
    profile: &ResolvedEnginePackages,
) -> RewriteOutcome {
    if is_full_profile(profile) || id.starts_with("feature-coverage.") {
        return RewriteOutcome::Unchanged;
    }
    match rewrite_cargo_command(command, inventory, profile) {
        CommandOutcome::Unchanged => RewriteOutcome::Unchanged,
        CommandOutcome::LeftOut(reason) => RewriteOutcome::LeftOut(reason),
        CommandOutcome::Rewritten(rewritten) => RewriteOutcome::Rewritten {
            lines: vec![rewritten.clone()],
            command: rewritten,
        },
    }
}

enum CommandOutcome {
    Unchanged,
    Rewritten(Vec<String>),
    LeftOut(String),
}

struct ParsedCargo<'a> {
    /// Words up to and including the subcommand (`cargo`, global flags, `test` / `nextest run` / ...).
    prefix: &'a [String],
    /// Subcommand kind and normalized prefix for `cargo_command_selection`.
    kind: CargoSelectionCommand,
    normalized_prefix: &'static [&'static str],
    /// Arguments between subcommand and `--`.
    cargo_args: &'a [String],
    /// Trailing `--` and everything after it.
    tail: &'a [String],
    /// Whether this subcommand executes tests.
    runs_tests: bool,
}

fn parse_cargo(command: &[String]) -> Option<ParsedCargo<'_>> {
    let mut index = 0;
    if command.first().map(String::as_str) == Some(ANDROID_NDK) {
        index += 1;
    }
    if command.get(index).map(String::as_str) != Some("cargo") {
        return None;
    }
    index += 1;
    while let Some(word) = command.get(index).map(String::as_str) {
        if matches!(word, "--config" | "-Z" | "--color") && index + 1 < command.len() {
            index += 2;
        } else if word.starts_with('+')
            || matches!(
                word,
                "--locked" | "--offline" | "--frozen" | "-q" | "--quiet" | "-v" | "--verbose"
            )
        {
            index += 1;
        } else {
            break;
        }
    }
    let (kind, normalized_prefix, subcommand_len, runs_tests) = match command[index..]
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["test" | "t", ..] => (CargoSelectionCommand::Test, &["test"][..], 1, true),
        ["nextest", "run", ..] => (CargoSelectionCommand::Test, &["nextest", "run"][..], 2, true),
        ["bench", ..] => (CargoSelectionCommand::Test, &["test"][..], 1, false),
        ["build" | "b", ..] | ["run" | "r", ..] => (CargoSelectionCommand::Build, &["build"][..], 1, false),
        ["check" | "c", ..] | ["doc" | "d", ..] => (CargoSelectionCommand::Check, &["check"][..], 1, false),
        ["clippy", ..] => (CargoSelectionCommand::Clippy, &["clippy"][..], 1, false),
        _ => return None,
    };
    let args_start = index + subcommand_len;
    let separator = command[args_start..]
        .iter()
        .position(|word| word == "--")
        .map_or(command.len(), |offset| args_start + offset);
    Some(ParsedCargo {
        prefix: &command[..args_start],
        kind,
        normalized_prefix,
        cargo_args: &command[args_start..separator],
        tail: &command[separator..],
        runs_tests,
    })
}

fn rewrite_cargo_command(
    command: &[String],
    inventory: &CargoInventory,
    profile: &ResolvedEnginePackages,
) -> CommandOutcome {
    let Some(parsed) = parse_cargo(command) else {
        return CommandOutcome::Unchanged;
    };
    let selection_line = parsed
        .normalized_prefix
        .iter()
        .copied()
        .chain(parsed.cargo_args.iter().map(String::as_str))
        .collect::<Vec<_>>();
    let Ok(selection) = cargo_command_selection(parsed.kind, &selection_line) else {
        return CommandOutcome::Unchanged;
    };
    let cargo = &selection.cargo;
    let scoped = cargo
        .packages
        .iter()
        .filter_map(|package| Some((*package, scoped_host_context(package)?)))
        .collect::<Vec<_>>();
    if scoped.is_empty() {
        return CommandOutcome::Unchanged;
    }
    if cargo.all_features {
        return CommandOutcome::LeftOut(OUTSIDE_PROFILE_REASON.to_owned());
    }
    if cargo.no_default_features {
        for (host, context) in &scoped {
            let Some(package) = inventory.packages.get(*host) else {
                continue;
            };
            let host_selection = selection_for_host(host, package, cargo);
            let Ok(enabled) = enabled_features(host, package, &host_selection) else {
                return CommandOutcome::LeftOut(OUTSIDE_PROFILE_REASON.to_owned());
            };
            let required = packages_enabled_on_host(*context, &enabled);
            if required.iter().any(|id| !profile.contains(id)) {
                return CommandOutcome::LeftOut(OUTSIDE_PROFILE_REASON.to_owned());
            }
        }
        return CommandOutcome::Unchanged;
    }

    // Default-features command: rewrite only single-package scoped host builds.
    let [host] = cargo.packages.as_slice() else {
        return CommandOutcome::Unchanged;
    };
    let Some(context) = scoped_host_context(host) else {
        return CommandOutcome::Unchanged;
    };
    let Some(package) = inventory.packages.get(*host) else {
        return CommandOutcome::Unchanged;
    };

    let extra_features = split_features(&cargo.features);
    if !extra_features.is_empty() {
        let extra_joined = extra_features.join(",");
        let extra_only = CargoCommandSelection {
            features: vec![extra_joined.as_str()],
            no_default_features: true,
            ..CargoCommandSelection::default()
        };
        let Ok(extra_enabled) = enabled_features(host, package, &extra_only) else {
            return CommandOutcome::LeftOut(OUTSIDE_PROFILE_REASON.to_owned());
        };
        let extra_packages = packages_enabled_on_host(context, &extra_enabled);
        if extra_packages.iter().any(|id| !profile.contains(id)) {
            return CommandOutcome::LeftOut(OUTSIDE_PROFILE_REASON.to_owned());
        }
    }

    let mut combined = scoped_cargo_features(context, profile);
    for feature in &extra_features {
        if !combined.iter().any(|existing| existing == feature) {
            combined.push(feature.clone());
        }
    }

    let combined_joined = combined.join(",");
    let rewritten_selection = CargoCommandSelection {
        features: if combined.is_empty() {
            Vec::new()
        } else {
            vec![combined_joined.as_str()]
        },
        no_default_features: true,
        ..CargoCommandSelection::default()
    };
    let Ok(rewritten_enabled) = enabled_features(host, package, &rewritten_selection) else {
        return CommandOutcome::LeftOut(OUTSIDE_PROFILE_REASON.to_owned());
    };
    if !targets_reachable(package, &rewritten_enabled, cargo, parsed.runs_tests) {
        return CommandOutcome::LeftOut(OUTSIDE_PROFILE_REASON.to_owned());
    }

    CommandOutcome::Rewritten(rebuild_cargo_command(&parsed, &combined))
}

fn selection_for_host<'a>(
    host: &str,
    package: &InventoryPackage,
    cargo: &CargoCommandSelection<'a>,
) -> CargoCommandSelection<'a> {
    let features = cargo
        .features
        .iter()
        .flat_map(|raw| raw.split([',', ' ']))
        .filter(|feature| !feature.is_empty())
        .filter(|feature| match feature.split_once('/') {
            None => true,
            Some((scope, _)) => scope == host || package.dependency_available_features.contains_key(scope),
        })
        .collect();
    CargoCommandSelection {
        features,
        no_default_features: cargo.no_default_features,
        all_features: cargo.all_features,
        ..CargoCommandSelection::default()
    }
}

fn split_features(raw_lists: &[&str]) -> Vec<String> {
    let mut features = Vec::new();
    for raw in raw_lists {
        for feature in raw.split([',', ' ']) {
            if !feature.is_empty() && !features.iter().any(|existing| existing == feature) {
                features.push(feature.to_owned());
            }
        }
    }
    features
}

fn targets_reachable(
    package: &InventoryPackage,
    enabled: &BTreeSet<String>,
    cargo: &CargoCommandSelection<'_>,
    runs_tests: bool,
) -> bool {
    if cargo.targets.is_empty() {
        return !runs_tests || !default_executing_targets(package, enabled, true).is_empty();
    }
    for selector in &cargo.targets {
        if !matches!(
            selector,
            CargoTargetSelector::Lib
                | CargoTargetSelector::Doc
                | CargoTargetSelector::Bin(_)
                | CargoTargetSelector::IntegrationTest(_)
                | CargoTargetSelector::Example(_)
                | CargoTargetSelector::Bench(_)
        ) {
            continue;
        }
        let reachable = package.targets.iter().any(|target| {
            matches!(resolved_target(selector, target), ResolvedTargetSelection::Selected(_))
                && target.feature_configuration_matches(enabled)
        });
        if !reachable {
            return false;
        }
    }
    true
}

fn rebuild_cargo_command(parsed: &ParsedCargo<'_>, features: &[String]) -> Vec<String> {
    let mut command = parsed.prefix.to_vec();
    let mut index = 0;
    let mut inserted = false;
    while index < parsed.cargo_args.len() {
        let arg = parsed.cargo_args[index].as_str();
        match arg {
            "--features" | "-F" => {
                index += 2;
                continue;
            }
            _ if arg.starts_with("--features=") || (arg.starts_with("-F") && arg.len() > 2) => {
                index += 1;
                continue;
            }
            "-p" | "--package" => {
                command.push(parsed.cargo_args[index].clone());
                if let Some(next) = parsed.cargo_args.get(index + 1) {
                    command.push(next.clone());
                    index += 2;
                } else {
                    index += 1;
                }
                if !inserted {
                    push_scoped_flags(&mut command, features);
                    inserted = true;
                }
            }
            _ if arg.starts_with("--package=") => {
                command.push(parsed.cargo_args[index].clone());
                index += 1;
                if !inserted {
                    push_scoped_flags(&mut command, features);
                    inserted = true;
                }
            }
            _ => {
                command.push(parsed.cargo_args[index].clone());
                index += 1;
            }
        }
    }
    if !inserted {
        push_scoped_flags(&mut command, features);
    }
    command.extend_from_slice(parsed.tail);
    command
}

fn push_scoped_flags(command: &mut Vec<String>, features: &[String]) {
    command.push("--no-default-features".to_owned());
    if !features.is_empty() {
        command.push("--features".to_owned());
        command.push(features.join(","));
    }
}

fn replace_tool_line(lines: &[Vec<String>], old_command: &[String], new_command: &[String]) -> Vec<Vec<String>> {
    let mut replaced = false;
    lines
        .iter()
        .map(|line| {
            if !replaced && line.ends_with(old_command) {
                let prefix_len = line.len() - old_command.len();
                let mut updated = line[..prefix_len].to_vec();
                updated.extend_from_slice(new_command);
                replaced = true;
                updated
            } else {
                line.clone()
            }
        })
        .collect()
}

/// Splits a multi-package `cargo clippy` command (as run by `just lint`) under
/// a narrow `profile`: non-scoped crates stay together and each scoped host
/// runs with `--no-default-features` and its profile-scoped features.
pub fn split_lint_command(
    expanded: &[String],
    inventory: &CargoInventory,
    profile: &ResolvedEnginePackages,
) -> Vec<Vec<String>> {
    if is_full_profile(profile) {
        return vec![expanded.to_vec()];
    }
    let Some(parsed) = parse_cargo(expanded) else {
        return vec![expanded.to_vec()];
    };
    let mut packages = Vec::new();
    let mut scoped_hosts = Vec::new();
    let mut raw_features = Vec::new();
    let mut common_flags = Vec::new();
    let mut index = 0;
    while index < parsed.cargo_args.len() {
        let arg = parsed.cargo_args[index].as_str();
        match arg {
            "-p" | "--package" => {
                if let Some(pkg) = parsed.cargo_args.get(index + 1) {
                    packages.push(pkg.as_str());
                    if let Some(context) = scoped_host_context(pkg)
                        && !scoped_hosts.iter().any(|(name, _)| *name == pkg.as_str())
                    {
                        scoped_hosts.push((pkg.as_str(), context));
                    }
                    index += 2;
                } else {
                    index += 1;
                }
            }
            _ if arg.starts_with("--package=") => {
                let pkg = &arg["--package=".len()..];
                packages.push(pkg);
                if let Some(context) = scoped_host_context(pkg)
                    && !scoped_hosts.iter().any(|(name, _)| *name == pkg)
                {
                    scoped_hosts.push((pkg, context));
                }
                index += 1;
            }
            "--features" | "-F" => {
                if let Some(value) = parsed.cargo_args.get(index + 1) {
                    raw_features.extend(value.split([',', ' ']).filter(|item| !item.is_empty()));
                    index += 2;
                } else {
                    index += 1;
                }
            }
            _ if arg.starts_with("--features=") => {
                let value = &arg["--features=".len()..];
                raw_features.extend(value.split([',', ' ']).filter(|item| !item.is_empty()));
                index += 1;
            }
            "--no-default-features" | "--all-features" => {
                index += 1;
            }
            _ => {
                common_flags.push(parsed.cargo_args[index].clone());
                index += 1;
            }
        }
    }
    if scoped_hosts.is_empty() {
        return vec![expanded.to_vec()];
    }
    let scoped_names = scoped_hosts.iter().map(|(name, _)| *name).collect::<BTreeSet<_>>();
    let other_packages = packages
        .iter()
        .copied()
        .filter(|pkg| !scoped_names.contains(*pkg))
        .collect::<Vec<_>>();

    let mut commands = Vec::new();
    if !other_packages.is_empty() {
        let mut command = parsed.prefix.to_vec();
        for pkg in &other_packages {
            command.push("-p".to_owned());
            command.push((*pkg).to_owned());
        }
        command.extend(common_flags.iter().cloned());
        for feature in &raw_features {
            if let Some((scope, _)) = feature.split_once('/')
                && scoped_names.contains(scope)
            {
                continue;
            }
            command.push("--features".to_owned());
            command.push((*feature).to_owned());
        }
        command.extend_from_slice(parsed.tail);
        commands.push(command);
    }

    for (host, context) in scoped_hosts {
        let mut features = scoped_cargo_features(context, profile);
        let host_pkg = inventory.packages.get(host);
        for raw in &raw_features {
            let local = match raw.split_once('/') {
                Some((scope, feat)) if scope == host => feat,
                None if other_packages.is_empty() => raw,
                _ => continue,
            };
            if features.iter().any(|existing| existing == local) {
                continue;
            }
            let fits_profile = host_pkg.is_some_and(|package| {
                let check = CargoCommandSelection {
                    features: vec![local],
                    no_default_features: true,
                    ..CargoCommandSelection::default()
                };
                enabled_features(host, package, &check).is_ok_and(|enabled| {
                    packages_enabled_on_host(context, &enabled)
                        .iter()
                        .all(|id| profile.contains(id))
                })
            });
            if fits_profile {
                features.push(local.to_owned());
            }
        }
        let mut command = parsed.prefix.to_vec();
        command.push("-p".to_owned());
        command.push(host.to_owned());
        command.extend(common_flags.iter().cloned());
        push_scoped_flags(&mut command, &features);
        command.extend_from_slice(parsed.tail);
        commands.push(command);
    }
    commands
}
