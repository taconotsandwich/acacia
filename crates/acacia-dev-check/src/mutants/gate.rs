use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

use serde::Deserialize;

use acacia_dev_support::process_helpers::exit_status_label;

use super::features::{StepFeatures, step_features};

#[derive(Debug, Deserialize)]
struct Plan {
    steps: Vec<PlanStep>,
    left_out: Vec<LeftOutStep>,
}

#[derive(Clone, Debug, Deserialize)]
struct PlanStep {
    id: String,
    #[serde(default)]
    env: BTreeMap<String, String>,
    /// The step's cargo command; none for a step that runs a recipe.
    #[serde(default)]
    command: Option<Vec<String>>,
}

#[derive(Debug, Deserialize)]
struct LeftOutStep {
    id: String,
    #[serde(default)]
    missing_hosts: Vec<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum PackageGate {
    In,
    LeftOut(Vec<String>),
    Missing,
}

pub(super) struct Gate {
    host_tiers: Vec<String>,
    cross_tiers: Vec<String>,
    steps: BTreeMap<String, PlanStep>,
    left_out: BTreeMap<String, Vec<String>>,
}

impl Gate {
    pub(super) fn load(root: &Path, host_tiers: &str, cross_tiers: &str) -> Result<Self, String> {
        let host_tiers = tiers(host_tiers);
        let cross_tiers = tiers(cross_tiers);
        let plan = plan(root, &host_tiers, &cross_tiers, &[])?;
        Ok(Self::from_plan(plan, host_tiers, cross_tiers))
    }

    fn from_plan(plan: Plan, host_tiers: Vec<String>, cross_tiers: Vec<String>) -> Self {
        let steps = plan
            .steps
            .into_iter()
            .filter_map(|step| {
                if breadth_package(&step.id).is_some() {
                    Some((step.id.clone(), step))
                } else {
                    None
                }
            })
            .collect();
        let left_out = plan
            .left_out
            .into_iter()
            .filter_map(|step| {
                if breadth_package(&step.id).is_some() {
                    Some((step.id, step.missing_hosts))
                } else {
                    None
                }
            })
            .collect();
        Self {
            host_tiers,
            cross_tiers,
            steps,
            left_out,
        }
    }

    pub(super) fn package(&self, name: &str) -> PackageGate {
        if self.steps.keys().any(|id| package_step(id, name)) {
            return PackageGate::In;
        }
        let mut found = false;
        let mut hosts = Vec::new();
        for (id, missing_hosts) in &self.left_out {
            if package_step(id, name) {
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

    /// The breadth steps of `package` and each test package that run on this host, in id order.
    pub(super) fn package_steps(&self, package: &str, test_packages: &[String]) -> Vec<String> {
        let mut steps: Vec<String> = Vec::new();
        for name in std::iter::once(package).chain(test_packages.iter().map(String::as_str)) {
            for id in self.steps.keys().filter(|id| package_step(id, name)) {
                if !steps.contains(id) {
                    steps.push(id.clone());
                }
            }
        }
        steps
    }

    /// What each breadth step of `package` that runs on this host turns on.
    pub(super) fn step_features(&self, package: &str) -> Vec<StepFeatures> {
        self.steps
            .iter()
            .filter(|(id, _)| package_step(id, package))
            .map(|(_, step)| step_features(step.command.as_deref().unwrap_or_default()))
            .collect()
    }

    pub(super) fn admit(&self, names: &[String]) -> Vec<String> {
        names
            .iter()
            .filter_map(|name| match self.package(name) {
                PackageGate::In => Some(name.clone()),
                PackageGate::LeftOut(hosts) => {
                    println!(
                        "==> Not run on this host, left out: {name} (needs hosts: {})",
                        hosts_label(&hosts)
                    );
                    None
                }
                PackageGate::Missing => {
                    println!("==> No breadth verifier step, left out: {name}");
                    None
                }
            })
            .collect()
    }

    pub(super) fn require_package(&self, name: &str) -> Result<(), String> {
        match self.package(name) {
            PackageGate::In => Ok(()),
            PackageGate::LeftOut(hosts) => Err(format!(
                "package {name} is left out on this host; it needs hosts: {}",
                hosts_label(&hosts)
            )),
            PackageGate::Missing => Err(format!("package {name} has no breadth verifier step")),
        }
    }

    pub(super) fn selected_environment(
        &self,
        root: &Path,
        step_ids: &[String],
    ) -> Result<BTreeMap<String, String>, String> {
        let plan = plan(root, &self.host_tiers, &self.cross_tiers, step_ids)?;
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
        merge_environment(&selected)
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
                "mutation baseline failed with {}; see the run-steps summary above",
                exit_status_label(status)
            ))
        }
    }
}

#[derive(Debug, Deserialize)]
pub(super) struct MutationOutcomes {
    pub(super) total_mutants: u64,
    pub(super) missed: u64,
    pub(super) caught: u64,
    pub(super) timeout: u64,
    pub(super) unviable: u64,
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

pub(super) fn read_outcomes(output: &Path) -> Result<(MutationOutcomes, PathBuf), String> {
    let report = output.join("mutants.out");
    let outcomes_path = report.join("outcomes.json");
    let outcomes =
        fs::read_to_string(&outcomes_path).map_err(|error| format!("read {}: {error}", outcomes_path.display()))?;
    let outcomes =
        serde_json::from_str(&outcomes).map_err(|error| format!("parse {}: {error}", outcomes_path.display()))?;
    Ok((outcomes, report.join("missed.txt")))
}

pub(super) fn summary_line(outcomes: &MutationOutcomes, missed_path: &Path) -> Result<String, String> {
    let score = score(outcomes)?;
    Ok(format!(
        "==> Mutation outcomes: {} caught, {} missed, {} timeout, {} unviable, score {score:.2}%; {}",
        outcomes.caught,
        outcomes.missed,
        outcomes.timeout,
        outcomes.unviable,
        missed_path.display()
    ))
}

pub(super) fn print_summary(output: &Path) -> Result<(), String> {
    let (outcomes, missed_path) = read_outcomes(output)?;
    println!("{}", summary_line(&outcomes, &missed_path)?);
    Ok(())
}

/// The percent of tested mutants caught. A timed-out mutant counts as caught:
/// a mutant that makes code loop forever can only time out, and a hung test
/// fails its suite.
pub(super) fn score(outcomes: &MutationOutcomes) -> Result<f64, String> {
    let (detected, tested) = score_parts(outcomes)?;
    Ok(detected as f64 * 100.0 / tested as f64)
}

/// The caught and timed-out mutants, and those plus the missed ones.
pub(super) fn score_parts(outcomes: &MutationOutcomes) -> Result<(u128, u128), String> {
    if outcomes.total_mutants == 0 {
        return Err(
            "mutation report says zero mutants were tested; an empty scope means the gate is inert".to_string(),
        );
    }
    let detected = u128::from(outcomes.caught) + u128::from(outcomes.timeout);
    let tested = detected + u128::from(outcomes.missed);
    if tested == 0 {
        return Err(
            "mutation report has no caught, missed, or timed-out mutants; an empty score \
             denominator means the gate is inert"
                .to_string(),
        );
    }
    Ok((detected, tested))
}

fn plan(root: &Path, host_tiers: &[String], cross_tiers: &[String], steps: &[String]) -> Result<Plan, String> {
    let mut command = Command::new("just");
    command.current_dir(root).arg("plan").args(host_tiers);
    for tier in cross_tiers {
        command.args(["--skip-tier", tier]);
    }
    if steps.is_empty() {
        command.args(["--only", "breadth."]);
    } else {
        for step in steps {
            command.args(["--step", step]);
        }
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

/// A package's breadth steps are `breadth.<package>` and its variant or explicit rows,
/// `breadth.<package>.<label>`. Package names never contain a dot.
fn package_step(id: &str, package: &str) -> bool {
    breadth_package(id)
        .and_then(|rest| rest.strip_prefix(package))
        .is_some_and(|label| label.is_empty() || label.starts_with('.'))
}

fn breadth_package(id: &str) -> Option<&str> {
    id.strip_prefix("breadth.")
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
