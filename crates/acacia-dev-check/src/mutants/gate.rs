use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

use serde::Deserialize;

use acacia_dev_support::process_helpers::exit_status_label;

use super::features::{self, StepFeatures, group_features, parse_group, step_features};

#[derive(Debug, Deserialize)]
struct Plan {
    steps: Vec<PlanStep>,
    left_out: Vec<LeftOutStep>,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct PlanStep {
    id: String,
    #[serde(default)]
    env: BTreeMap<String, String>,
    /// The step's cargo command; none for a step that runs a recipe.
    #[serde(default)]
    command: Option<Vec<String>>,
    /// How run-steps runs the step's tests, such as `libtest`.
    #[serde(default)]
    kind: Option<String>,
    /// The build the step shares with others: `<package>[<features>]` and
    /// what else sets the build apart.
    #[serde(default)]
    group: Option<String>,
    /// The `cargo test --no-run` that builds a recipe step's tests.
    #[serde(default)]
    list: Option<Vec<String>>,
    /// Probes required to run the step on this host.
    #[serde(default)]
    probe: Vec<String>,
    /// Producer step IDs this step depends on.
    #[serde(default)]
    after: Vec<String>,
    /// The build folders the step reads or writes, such as the fixtures a
    /// producer publishes.
    #[serde(default)]
    folders: Vec<PathBuf>,
}

#[derive(Debug, Deserialize)]
struct LeftOutStep {
    id: String,
    #[serde(default)]
    missing_hosts: Vec<String>,
    #[serde(default)]
    kind: Option<String>,
    #[serde(default)]
    group: Option<String>,
}

/// What a baseline's steps build with and in.
pub(super) struct Selected {
    /// The steps' environment, which cargo-mutants runs with. A target
    /// directory is not in it: cargo-mutants builds in its own.
    pub(super) environment: BTreeMap<String, String>,
    pub(super) folders: BTreeSet<PathBuf>,
    /// The target directories the steps name, relative ones to the checkout.
    pub(super) targets: Vec<PathBuf>,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum PackageGate {
    In,
    /// No breadth step: the package's own single-package test steps, by id.
    Named(Vec<String>),
    LeftOut(Vec<String>),
    Missing,
}

/// The steps that test packages on this host: a package's breadth steps,
/// or, for a package with none here or elsewhere, every single-package
/// libtest step of it. Each maps its id to the package it tests.
pub(super) struct Gate {
    host_tiers: Vec<String>,
    cross_tiers: Vec<String>,
    steps: BTreeMap<String, (String, PlanStep)>,
    /// Unprobed, fixture-free single-package `nextest` steps outside `steps`,
    /// keyed by the package they test, so their features also compile during
    /// mutation runs.
    extra_feature_steps: BTreeMap<String, Vec<PlanStep>>,
    /// The same steps this host cannot run, with the hosts they need.
    left_out: BTreeMap<String, (String, Vec<String>)>,
}

impl Gate {
    pub(super) fn load(root: &Path, host_tiers: &str, cross_tiers: &str) -> Result<Self, String> {
        let host_tiers = tiers(host_tiers);
        let cross_tiers = tiers(cross_tiers);
        let plan = plan(root, &host_tiers, &cross_tiers, &[])?;
        Ok(Self::from_plan(plan, host_tiers, cross_tiers))
    }

    fn from_plan(plan: Plan, host_tiers: Vec<String>, cross_tiers: Vec<String>) -> Self {
        let breadth: BTreeSet<String> = plan
            .steps
            .iter()
            .map(|step| step.id.as_str())
            .chain(plan.left_out.iter().map(|step| step.id.as_str()))
            .filter_map(breadth_package)
            .map(str::to_owned)
            .collect();
        let tested = |id: &str, kind: Option<&str>, group: Option<&str>| match breadth_package(id) {
            Some(package) => Some(package.to_owned()),
            None => single_package(kind, group)
                .filter(|package| !breadth.contains(*package))
                .map(str::to_owned),
        };
        let mut steps = BTreeMap::new();
        let mut extra_feature_steps: BTreeMap<String, Vec<PlanStep>> = BTreeMap::new();
        for step in plan.steps {
            if let Some(package) = tested(&step.id, step.kind.as_deref(), step.group.as_deref()) {
                steps.insert(step.id.clone(), (package, step));
            } else if let Some(package) = extra_feature_package(&step) {
                extra_feature_steps.entry(package.to_owned()).or_default().push(step);
            }
        }
        let left_out = plan
            .left_out
            .into_iter()
            .filter_map(|step| {
                let package = tested(&step.id, step.kind.as_deref(), step.group.as_deref())?;
                Some((step.id, (package, step.missing_hosts)))
            })
            .collect();
        Self {
            host_tiers,
            cross_tiers,
            steps,
            extra_feature_steps,
            left_out,
        }
    }

    pub(super) fn package(&self, name: &str) -> PackageGate {
        let ids: Vec<String> = self
            .steps
            .iter()
            .filter(|(_, (package, _))| package == name)
            .map(|(id, _)| id.clone())
            .collect();
        if let Some(first) = ids.first() {
            return if breadth_package(first).is_some() {
                PackageGate::In
            } else {
                PackageGate::Named(ids)
            };
        }
        let mut found = false;
        let mut hosts = Vec::new();
        for (package, missing_hosts) in self.left_out.values() {
            if package == name {
                found = true;
                hosts.extend(missing_hosts.iter().cloned());
            }
        }
        if found {
            hosts.sort();
            hosts.dedup();
            PackageGate::LeftOut(hosts)
        } else {
            PackageGate::Missing
        }
    }

    /// The steps of `package` and each test package that run on this host, in id order.
    pub(super) fn package_steps(&self, package: &str, test_packages: &[String]) -> Vec<String> {
        let mut steps: Vec<String> = Vec::new();
        for name in std::iter::once(package).chain(test_packages.iter().map(String::as_str)) {
            for (id, _) in self.steps.iter().filter(|(_, (tested, _))| tested == name) {
                if !steps.contains(id) {
                    steps.push(id.clone());
                }
            }
        }
        steps
    }

    /// What each gating step and unprobed fixture-free single-package
    /// `nextest` step of `package` that runs on this host turns on: its
    /// `command`, its `list` `cargo test --no-run`, or its `group` when
    /// neither command is present.
    pub(super) fn step_features(&self, package: &str) -> Vec<StepFeatures> {
        self.steps
            .values()
            .filter(|(tested, _)| tested == package)
            .map(|(_, step)| step)
            .chain(self.extra_feature_steps.get(package).into_iter().flatten())
            .map(plan_step_features)
            .collect()
    }

    /// Whether a single step in `step_ids` builds and tests the single
    /// selected package with exact cargo feature arguments `features`. Only
    /// then has the verifier baseline already passed the exact mutation build.
    pub(super) fn baseline_matches_features(
        &self,
        step_ids: &[String],
        selected: &[(&str, BTreeSet<&str>)],
        features: &[String],
    ) -> bool {
        let [(package, declared)] = selected else {
            return false;
        };
        step_ids.iter().any(|id| {
            let Some((tested, step)) = self.steps.get(id) else {
                return false;
            };
            if tested != package {
                return false;
            }
            let enabled = features::enabled(package, declared, &[plan_step_features(step)]);
            features::arguments(&enabled) == features
        })
    }

    pub(super) fn admit(&self, names: &[String]) -> Vec<String> {
        names
            .iter()
            .filter_map(|name| match self.package(name) {
                PackageGate::In => Some(name.clone()),
                PackageGate::Named(ids) => {
                    println!("{}", named_line(name, &ids));
                    Some(name.clone())
                }
                PackageGate::LeftOut(hosts) => {
                    println!(
                        "==> Not run on this host, left out: {name} (needs hosts: {})",
                        hosts_label(&hosts)
                    );
                    None
                }
                PackageGate::Missing => {
                    println!("==> No breadth or single-package test step, left out: {name}");
                    None
                }
            })
            .collect()
    }

    pub(super) fn require_package(&self, name: &str) -> Result<(), String> {
        match self.package(name) {
            PackageGate::In => Ok(()),
            PackageGate::Named(ids) => {
                println!("{}", named_line(name, &ids));
                Ok(())
            }
            PackageGate::LeftOut(hosts) => Err(format!(
                "package {name} is left out on this host; it needs hosts: {}",
                hosts_label(&hosts)
            )),
            PackageGate::Missing => Err(format!("package {name} has no breadth or single-package test step")),
        }
    }

    /// What the steps `step_ids` build with and in: their environment, the
    /// build folders those steps and their producers use, and the target
    /// directories the steps name.
    pub(super) fn selected(&self, root: &Path, step_ids: &[String]) -> Result<Selected, String> {
        let plan = plan(root, &self.host_tiers, &self.cross_tiers, step_ids)?;
        let folders = plan
            .steps
            .iter()
            .flat_map(|step| step.folders.iter().cloned())
            .collect();
        let steps: BTreeMap<_, _> = plan.steps.into_iter().map(|step| (step.id.clone(), step)).collect();
        let left_out: BTreeMap<_, _> = plan
            .left_out
            .into_iter()
            .map(|step| (step.id, step.missing_hosts))
            .collect();
        let selected = step_ids
            .iter()
            .map(|id| {
                steps.get(id).cloned().ok_or_else(|| {
                    let reason = left_out
                        .get(id)
                        .map(|hosts| format!("; it needs hosts: {}", hosts_label(hosts)))
                        .unwrap_or_default();
                    format!("baseline step {id} is not available on this host{reason}")
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        let mut targets: Vec<PathBuf> = Vec::new();
        for step in &selected {
            if let Some(target) = step.env.get("CARGO_TARGET_DIR") {
                let target = PathBuf::from(target);
                if !targets.contains(&target) {
                    targets.push(target);
                }
            }
        }
        Ok(Selected {
            environment: merge_environment(&selected)?,
            folders,
            targets,
        })
    }

    pub(super) fn baseline(&self, root: &Path, step_ids: &[String], log_dir: &Path) -> Result<Duration, String> {
        let mut command = Command::new("just");
        command.current_dir(root).arg("check").args(&self.host_tiers);
        for tier in &self.cross_tiers {
            command.args(["--skip-tier", tier]);
        }
        for id in step_ids {
            command.args(["--step", id]);
        }
        command.args([
            "--log-dir",
            log_dir
                .to_str()
                .ok_or_else(|| format!("baseline log path is not UTF-8: {}", log_dir.display()))?,
        ]);
        let started = Instant::now();
        let status = command
            .status()
            .map_err(|error| format!("start mutation baseline: {error}"))?;
        if status.success() {
            Ok(started.elapsed())
        } else {
            Err(format!(
                "mutation baseline failed with {}; see the run-steps summary above and the step logs in {}",
                exit_status_label(status),
                log_dir.display()
            ))
        }
    }
}

pub(super) fn package_output(root: &Path, package: &str, shard: Option<&str>) -> Result<PathBuf, String> {
    let mut output = root.join("target/mutants").join(package);
    if let Some(shard) = shard {
        output.set_file_name(format!("{package}-{}", shard_suffix(shard)?));
    }
    Ok(output)
}

pub(super) fn timeout(baseline: Duration) -> u64 {
    baseline.as_secs().saturating_mul(5).max(120)
}

fn plan(root: &Path, host_tiers: &[String], cross_tiers: &[String], steps: &[String]) -> Result<Plan, String> {
    let mut command = Command::new("just");
    command.current_dir(root).arg("plan").args(host_tiers);
    for tier in cross_tiers {
        command.args(["--skip-tier", tier]);
    }
    // With no steps named, the whole plan of these tiers: a package without
    // a breadth step is tested through its own steps, whatever their names.
    for step in steps {
        command.args(["--step", step]);
    }
    let output = command
        .arg("--json")
        .output()
        .map_err(|error| format!("plan mutation packages: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "plan mutation packages failed with {}: {}",
            exit_status_label(output.status),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    parse_plan(&output.stdout)
}

fn parse_plan(json: &[u8]) -> Result<Plan, String> {
    serde_json::from_slice(json).map_err(|error| format!("parse mutation plan: {error}"))
}

fn merge_environment(steps: &[PlanStep]) -> Result<BTreeMap<String, String>, String> {
    let mut merged: BTreeMap<String, (String, String)> = BTreeMap::new();
    for step in steps {
        for (key, value) in &step.env {
            if key == "CARGO_TARGET_DIR" {
                continue;
            }
            if let Some((first_step, first_value)) = merged.get(key) {
                if first_value != value {
                    return Err(format!(
                        "environment variable {key} differs between {first_step} and {}",
                        step.id
                    ));
                }
            } else {
                merged.insert(key.clone(), (step.id.clone(), value.clone()));
            }
        }
    }
    Ok(merged.into_iter().map(|(key, (_, value))| (key, value)).collect())
}

fn tiers(tiers: &str) -> Vec<String> {
    tiers.split_whitespace().map(str::to_owned).collect()
}

/// The package a breadth step tests: `breadth.<package>`, or a variant or
/// explicit row, `breadth.<package>.<label>`. Package names never contain a
/// dot.
fn breadth_package(id: &str) -> Option<&str> {
    let rest = id.strip_prefix("breadth.")?;
    Some(rest.split_once('.').map_or(rest, |(package, _)| package))
}

fn plan_step_features(step: &PlanStep) -> StepFeatures {
    if let Some(command) = step.command.as_deref().or(step.list.as_deref()) {
        step_features(command)
    } else if let Some(features) = step.group.as_deref().and_then(group_features) {
        features
    } else {
        step_features(&[])
    }
}

/// The one package a build group names when set apart by nothing but its own
/// target folder or `CARGO_INCREMENTAL=0`. A cross target, another profile or
/// another variable makes it some other build.
fn single_package_group(group: Option<&str>) -> Option<&str> {
    let (package, _, apart) = parse_group(group?)?;
    let own_folder = apart
        .strip_prefix(" target-dir=")
        .is_some_and(|folder| !folder.is_empty() && !folder.contains(' '));
    (apart.is_empty() || apart == " CARGO_INCREMENTAL=0" || own_folder).then_some(package)
}

/// The one package a libtest step builds and tests on the host.
fn single_package<'a>(kind: Option<&str>, group: Option<&'a str>) -> Option<&'a str> {
    (kind == Some("libtest")).then(|| single_package_group(group)).flatten()
}

/// An unprobed, fixture-free single-package `nextest` step whose features
/// complement the package's gating steps without needing extra producers or
/// host capabilities.
fn extra_feature_package(step: &PlanStep) -> Option<&str> {
    (step.kind.as_deref() == Some("nextest")
        && step.probe.is_empty()
        && step.after.is_empty()
        && step.folders.is_empty())
    .then(|| single_package_group(step.group.as_deref()))
    .flatten()
}

fn named_line(name: &str, ids: &[String]) -> String {
    format!(
        "==> No breadth verifier step, tested through its own steps: {name} ({})",
        ids.join(", ")
    )
}

fn hosts_label(hosts: &[String]) -> String {
    if hosts.is_empty() {
        "an unavailable producer".to_string()
    } else {
        hosts.join(", ")
    }
}

fn shard_suffix(shard: &str) -> Result<String, String> {
    let Some((index, count)) = shard.split_once('/') else {
        return Err("--shard must be k/N".to_string());
    };
    if count.contains('/') {
        return Err("--shard must be k/N".to_string());
    }
    let index = index.parse::<u64>().map_err(|_| "--shard must be k/N".to_string())?;
    let count = count.parse::<u64>().map_err(|_| "--shard must be k/N".to_string())?;
    if count == 0 || index >= count {
        return Err("--shard must name an index below its positive count".to_string());
    }
    Ok(format!("{index}-of-{count}"))
}

#[cfg(test)]
#[path = "../tests/mutants/gate.rs"]
mod tests;
