//! The features a mutation run builds a package with: every feature one of
//! its gating or single-package test steps turns on, so code behind a feature
//! is mutated and tested as those steps build it.

use std::collections::BTreeSet;

/// What one verifier step's cargo build turns on of the package it tests.
#[derive(Debug, Eq, PartialEq)]
pub(super) struct StepFeatures {
    /// `--all-features`.
    pub(super) all: bool,
    /// The package's `default` feature, unless `--no-default-features`.
    pub(super) default: bool,
    /// The features `--features` names, as written.
    pub(super) listed: Vec<String>,
}

/// Split a plan build group `<package>[<features>]<apart>`, returning
/// `(package, features_csv, apart)` when the package name is valid.
pub(super) fn parse_group(group: &str) -> Option<(&str, &str, &str)> {
    let (package, rest) = group.split_once('[')?;
    let (listed, apart) = rest.split_once(']')?;
    let valid = !package.is_empty() && !package.contains([' ', '[', ']']);
    valid.then_some((package, listed, apart))
}

/// What a plan build group `<package>[<features>]` turns on when the step has
/// no cargo command or `list` command of its own: the group explicitly lists
/// `default` when default features are enabled.
pub(super) fn group_features(group: &str) -> Option<StepFeatures> {
    let (_, listed, _) = parse_group(group)?;
    let mut default = false;
    let mut features = Vec::new();
    for feature in listed.split(',').filter(|feature| !feature.is_empty()) {
        if feature == "default" {
            default = true;
        } else {
            features.push(feature.to_owned());
        }
    }
    Some(StepFeatures {
        all: false,
        default,
        listed: features,
    })
}

pub(super) fn step_features(command: &[String]) -> StepFeatures {
    let mut features = StepFeatures {
        all: false,
        default: true,
        listed: Vec::new(),
    };
    let mut args = command.iter();
    while let Some(arg) = args.next() {
        let value = match arg.as_str() {
            "--" => break,
            "--all-features" => {
                features.all = true;
                continue;
            }
            "--no-default-features" => {
                features.default = false;
                continue;
            }
            "--features" | "-F" => args.next().map(String::as_str),
            _ => arg.strip_prefix("--features="),
        };
        if let Some(value) = value {
            features.listed.extend(
                value
                    .split([',', ' '])
                    .filter(|feature| !feature.is_empty())
                    .map(str::to_owned),
            );
        }
    }
    features
}

/// The features of `package` that one of its breadth `steps` turns on,
/// named `<package>/<feature>`; `declared` are the features the package
/// declares. A dependency's feature a step names, `<dependency>/<feature>`,
/// stays as written.
pub(super) fn enabled(package: &str, declared: &BTreeSet<&str>, steps: &[StepFeatures]) -> BTreeSet<String> {
    let mut enabled = BTreeSet::new();
    for step in steps {
        if step.all {
            enabled.extend(declared.iter().map(|feature| format!("{package}/{feature}")));
        }
        if step.default && declared.contains("default") {
            enabled.insert(format!("{package}/default"));
        }
        for feature in &step.listed {
            enabled.insert(if feature.contains('/') {
                feature.clone()
            } else {
                format!("{package}/{feature}")
            });
        }
    }
    enabled
}

/// The cargo arguments that turn on exactly `enabled`. cargo-mutants passes
/// them to every cargo command it runs, and cargo refuses a feature of a
/// package the command does not select.
pub(super) fn arguments(enabled: &BTreeSet<String>) -> Vec<String> {
    let mut arguments = vec!["--no-default-features".to_owned()];
    if !enabled.is_empty() {
        arguments.push("--features".to_owned());
        arguments.push(enabled.iter().map(String::as_str).collect::<Vec<_>>().join(","));
    }
    arguments
}

#[cfg(test)]
#[path = "../tests/mutants/features.rs"]
mod tests;
