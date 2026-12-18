use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

use serde::Deserialize;

use acacia_dev_support::process_helpers::exit_status_label;

use super::features::{self, StepFeatures, group_features, parse_group, step_features};
use super::gpu::{self, GpuStatus, PackageGpu};
use super::ledger::{self, Category};
use super::profile::EngineProfile;

#[derive(Debug, Deserialize)]
struct Plan {
    steps: Vec<PlanStep>,
    left_out: Vec<LeftOutStep>,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct PlanStep {
    id: String,
    #[serde(default)]
    tiers: Vec<String>,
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
    /// Whether an unavailable capability leaves the run passing.
    #[serde(default)]
    optional: bool,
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
    tiers: Vec<String>,
    #[serde(default)]
    missing_hosts: Vec<String>,
    #[serde(default)]
    missing_producers: Vec<String>,
    /// Why the run's engine profile leaves the step out, such as `outside
    /// profile` or `full only`.
    #[serde(default)]
    profile_reason: Option<String>,
    #[serde(default)]
    kind: Option<String>,
    #[serde(default)]
    group: Option<String>,
}

/// Why a plan leaves a step out: the hosts it needs, or the engine profile.
#[derive(Clone, Debug, Default)]
struct LeftOut {
    missing_hosts: Vec<String>,
    profile_reason: Option<String>,
}

impl LeftOut {
    fn of(step: &LeftOutStep, by_id: &BTreeMap<&str, &LeftOutStep>) -> Self {
        let profile_reason = step.profile_reason.clone().or_else(|| {
            (step.missing_hosts.is_empty()
                && !step.missing_producers.is_empty()
                && step
                    .missing_producers
                    .iter()
                    .all(|producer| producer_left_out_by_profile(producer, by_id, &mut BTreeSet::new())))
            .then(|| format!("after {}", step.missing_producers.join(", ")))
        });
        Self {
            missing_hosts: step.missing_hosts.clone(),
            profile_reason,
        }
    }

    /// What follows `baseline step <id> is not available on this host`.
    fn reason(&self) -> String {
        if !self.missing_hosts.is_empty() {
            format!("; it needs hosts: {}", hosts_label(&self.missing_hosts))
        } else if let Some(reason) = &self.profile_reason {
            format!("; the engine profile leaves it out ({reason})")
        } else {
            format!("; it needs hosts: {}", hosts_label(&[]))
        }
    }
}

/// Whether `id` is left out in `by_id` solely because of the engine profile
/// (directly, or through producers all left out solely by the engine profile).
fn producer_left_out_by_profile<'a>(
    id: &'a str,
    by_id: &BTreeMap<&'a str, &'a LeftOutStep>,
    visiting: &mut BTreeSet<&'a str>,
) -> bool {
    if !visiting.insert(id) {
        return false;
    }
    let Some(step) = by_id.get(id) else {
        return false;
    };
    if !step.missing_hosts.is_empty() {
        return false;
    }
    if step.profile_reason.is_some() {
        return true;
    }
    !step.missing_producers.is_empty()
        && step
            .missing_producers
            .iter()
            .all(|producer| producer_left_out_by_profile(producer, by_id, visiting))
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
    /// Every step of the package the plan names is left out by the engine
    /// profile, for these reasons.
    OutsideProfile(Vec<String>),
    Missing,
}

/// The steps that test packages on this host: a package's breadth steps,
/// or, for a package with none here or elsewhere, every single-package
/// libtest step of it. On a host where `probe::gpu-adapter-any` finds a usable
/// GPU, each package also includes its planned single-package `gpu`-tier test
/// steps. Each maps its id to the package it tests. A step the plan leaves
/// out, for another host or by the engine profile, never runs in a baseline
/// and turns on no feature of a mutation build, so no mutant is judged by it.
pub(super) struct Gate {
    host_tiers: Vec<String>,
    cross_tiers: Vec<String>,
    /// The one profile every plan and check of the run is scoped to.
    profile: EngineProfile,
    /// Whether this host has a usable GPU for GPU tests, and on which adapter.
    gpu: GpuStatus,
    steps: BTreeMap<String, (String, PlanStep)>,
    /// Unprobed, fixture-free single-package `nextest` steps outside `steps`,
    /// keyed by the package they test, so their features also compile during
    /// mutation runs.
    extra_feature_steps: BTreeMap<String, Vec<PlanStep>>,
    /// The same steps the plan leaves out, with why.
    left_out: BTreeMap<String, (String, LeftOut)>,
}

impl Gate {
    pub(super) fn load(
        root: &Path,
        host_tiers: &str,
        cross_tiers: &str,
        profile: EngineProfile,
    ) -> Result<Self, String> {
        let gpu = gpu::probe(root)?;
        println!("{}", gpu.announce());
        let host_tiers = tiers(host_tiers);
        let cross_tiers = tiers(cross_tiers);
        let plan = run_plan(plan_command(root, &host_tiers, &cross_tiers, &profile, &[]))?;
        Ok(Self::from_plan(plan, host_tiers, cross_tiers, profile, gpu))
    }

    fn from_plan(
        plan: Plan,
        host_tiers: Vec<String>,
        cross_tiers: Vec<String>,
        profile: EngineProfile,
        gpu: GpuStatus,
    ) -> Self {
        let include_gpu = gpu.has_gpu();
        let breadth: BTreeSet<String> = plan
            .steps
            .iter()
            .map(|step| step.id.as_str())
            .chain(plan.left_out.iter().map(|step| step.id.as_str()))
            .filter_map(breadth_package)
            .map(str::to_owned)
            .collect();
        let tested = |id: &str, tiers: &[String], kind: Option<&str>, group: Option<&str>| match breadth_package(id) {
            Some(package) => Some(package.to_owned()),
            None => single_package(kind, group)
                .filter(|package| !breadth.contains(*package) || (include_gpu && is_gpu_tier(tiers)))
                .map(str::to_owned),
        };
        let mut steps = BTreeMap::new();
        let mut extra_feature_steps: BTreeMap<String, Vec<PlanStep>> = BTreeMap::new();
        for step in plan.steps {
            if let Some(package) = tested(&step.id, &step.tiers, step.kind.as_deref(), step.group.as_deref()) {
                steps.insert(step.id.clone(), (package, step));
            } else if let Some(package) = extra_feature_package(&step) {
                extra_feature_steps.entry(package.to_owned()).or_default().push(step);
            }
        }
        let left_out_by_id: BTreeMap<&str, &LeftOutStep> =
            plan.left_out.iter().map(|step| (step.id.as_str(), step)).collect();
        let left_out = plan
            .left_out
            .iter()
            .filter_map(|step| {
                let package = tested(&step.id, &step.tiers, step.kind.as_deref(), step.group.as_deref())?;
                let why = LeftOut::of(step, &left_out_by_id);
                Some((step.id.clone(), (package, why)))
            })
            .collect();
        Self {
            host_tiers,
            cross_tiers,
            profile,
            gpu,
            steps,
            extra_feature_steps,
            left_out,
        }
    }

    /// The profile every plan and check of the run is scoped to.
    pub(super) fn profile(&self) -> &EngineProfile {
        &self.profile
    }

    /// The planned single-package `gpu`-tier test steps selected for `packages`
    /// on this host (empty when the host has no usable GPU).
    pub(super) fn gpu_steps_for(&self, packages: &[String]) -> Vec<String> {
        if !self.gpu.has_gpu() {
            return Vec::new();
        }
        let mut steps = Vec::new();
        for name in packages {
            for (id, (tested, step)) in &self.steps {
                if tested == name && is_gpu_tier(&step.tiers) && !steps.contains(id) {
                    steps.push(id.clone());
                }
            }
        }
        steps
    }

    /// Per-package GPU status for a run whose tests belong to `selected`,
    /// given the mutated package's ledger entries.
    pub(super) fn package_gpu(&self, selected: &[String], uncounted: &[&ledger::Entry]) -> PackageGpu {
        let steps = self.gpu_steps_for(selected);
        let has_gpu_entries = uncounted.iter().any(|entry| entry.category == Category::Gpu);
        self.gpu.for_package(steps, has_gpu_entries)
    }

    /// The GPU runtime variables (`ACACIA_REQUIRE_GPU`,
    /// `ACACIA_GPU_TEST_ADAPTER`, `LP_NUM_THREADS`) of `packages`' selected
    /// `gpu`-tier steps, for runs that take no gated baseline.
    pub(super) fn gpu_environment(&self, packages: &[String]) -> Result<BTreeMap<String, String>, String> {
        if !self.gpu.has_gpu() {
            return Ok(BTreeMap::new());
        }
        let selected: Vec<PlanStep> = self
            .steps
            .values()
            .filter(|(tested, step)| packages.contains(tested) && is_gpu_tier(&step.tiers))
            .map(|(_, step)| {
                let env = step
                    .env
                    .iter()
                    .filter(|(key, _)| {
                        matches!(
                            key.as_str(),
                            "ACACIA_REQUIRE_GPU" | "ACACIA_GPU_TEST_ADAPTER" | "LP_NUM_THREADS"
                        )
                    })
                    .map(|(key, value)| (key.clone(), value.clone()))
                    .collect();
                PlanStep { env, ..step.clone() }
            })
            .collect();
        merge_environment(&selected)
    }

    pub(super) fn package(&self, name: &str) -> PackageGate {
        let ids: Vec<String> = self
            .steps
            .iter()
            .filter(|(_, (package, _))| package == name)
            .map(|(id, _)| id.clone())
            .collect();
        if !ids.is_empty() {
            return if ids.iter().any(|id| breadth_package(id).is_some()) {
                PackageGate::In
            } else {
                PackageGate::Named(ids)
            };
        }
        let mut found = false;
        let mut hosts = Vec::new();
        let mut reasons = Vec::new();
        for (package, why) in self.left_out.values() {
            if package == name {
                found = true;
                hosts.extend(why.missing_hosts.iter().cloned());
                reasons.extend(why.profile_reason.iter().cloned());
            }
        }
        if !found {
            return PackageGate::Missing;
        }
        hosts.sort();
        hosts.dedup();
        reasons.sort();
        reasons.dedup();
        // A step another host must run is out here whatever the profile.
        if hosts.is_empty() && !reasons.is_empty() {
            PackageGate::OutsideProfile(reasons)
        } else {
            PackageGate::LeftOut(hosts)
        }
    }

    /// The steps of `name` that the engine profile leaves out, each with its
    /// reason: they are not the package's tests in this run.
    pub(super) fn left_out_by_profile(&self, name: &str) -> Vec<(&str, &str)> {
        self.left_out
            .iter()
            .filter(|(_, (package, why))| package == name && why.missing_hosts.is_empty())
            .filter_map(|(id, (_, why))| why.profile_reason.as_deref().map(|reason| (id.as_str(), reason)))
            .collect()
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
                PackageGate::In => {
                    self.report_left_out_by_profile(name);
                    Some(name.clone())
                }
                PackageGate::Named(ids) => {
                    println!("{}", named_line(name, &ids));
                    self.report_left_out_by_profile(name);
                    Some(name.clone())
                }
                PackageGate::LeftOut(hosts) => {
                    println!(
                        "==> Not run on this host, left out: {name} (needs hosts: {})",
                        hosts_label(&hosts)
                    );
                    None
                }
                PackageGate::OutsideProfile(reasons) => {
                    println!(
                        "==> Outside the engine profile, left out: {name} ({})",
                        reasons.join(", ")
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
            PackageGate::In => {
                self.report_left_out_by_profile(name);
                Ok(())
            }
            PackageGate::Named(ids) => {
                println!("{}", named_line(name, &ids));
                self.report_left_out_by_profile(name);
                Ok(())
            }
            PackageGate::LeftOut(hosts) => Err(format!(
                "package {name} is left out on this host; it needs hosts: {}",
                hosts_label(&hosts)
            )),
            PackageGate::OutsideProfile(reasons) => Err(format!(
                "package {name} is left out by engine profile {} ({}); name the comma list of its packages \
                 in --engine-profile",
                self.profile.describe(),
                reasons.join(", ")
            )),
            PackageGate::Missing => Err(format!("package {name} has no breadth or single-package test step")),
        }
    }

    fn report_left_out_by_profile(&self, name: &str) {
        if let Some(line) = left_out_by_profile_line(name, &self.left_out_by_profile(name)) {
            println!("{line}");
        }
    }

    /// What the steps `step_ids` build with and in: their environment, the
    /// build folders those steps and their producers use, and the target
    /// directories the steps name.
    pub(super) fn selected(&self, root: &Path, step_ids: &[String]) -> Result<Selected, String> {
        let plan = run_plan(self.plan_command(root, step_ids))?;
        let folders = plan
            .steps
            .iter()
            .flat_map(|step| step.folders.iter().cloned())
            .collect();
        let steps: BTreeMap<_, _> = plan.steps.into_iter().map(|step| (step.id.clone(), step)).collect();
        let left_out_by_id: BTreeMap<&str, &LeftOutStep> =
            plan.left_out.iter().map(|step| (step.id.as_str(), step)).collect();
        let left_out: BTreeMap<_, _> = plan
            .left_out
            .iter()
            .map(|step| (step.id.clone(), LeftOut::of(step, &left_out_by_id)))
            .collect();
        let selected = step_ids
            .iter()
            .map(|id| {
                steps.get(id).cloned().ok_or_else(|| {
                    let reason = left_out.get(id).map(LeftOut::reason).unwrap_or_default();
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

    /// The `just plan --json` of the run's tiers and profile, of `steps`
    /// alone when any are named.
    fn plan_command(&self, root: &Path, steps: &[String]) -> Command {
        plan_command(root, &self.host_tiers, &self.cross_tiers, &self.profile, steps)
    }

    /// The `just check` that runs `step_ids` as a baseline, with the run's
    /// tiers and profile, logging to `log_dir`.
    fn baseline_command(&self, root: &Path, step_ids: &[String], log_dir: &Path) -> Result<Command, String> {
        let mut command = Command::new("just");
        command.current_dir(root).arg("check");
        scope(&mut command, &self.host_tiers, &self.cross_tiers, &self.profile);
        for id in step_ids {
            command.args(["--step", id]);
        }
        command.args([
            "--log-dir",
            log_dir
                .to_str()
                .ok_or_else(|| format!("baseline log path is not UTF-8: {}", log_dir.display()))?,
        ]);
        Ok(command)
    }

    pub(super) fn baseline(&self, root: &Path, step_ids: &[String], log_dir: &Path) -> Result<Duration, String> {
        let mut command = self.baseline_command(root, step_ids, log_dir)?;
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

/// The host tiers, a `--skip-tier` for each cross tier and the run's
/// `--engine-profile`: what every plan and check of a run starts with.
fn scope(command: &mut Command, host_tiers: &[String], cross_tiers: &[String], profile: &EngineProfile) {
    command.args(host_tiers);
    for tier in cross_tiers {
        command.args(["--skip-tier", tier]);
    }
    command.args(profile.arguments());
}

fn plan_command(
    root: &Path,
    host_tiers: &[String],
    cross_tiers: &[String],
    profile: &EngineProfile,
    steps: &[String],
) -> Command {
    let mut command = Command::new("just");
    command.current_dir(root).arg("plan");
    scope(&mut command, host_tiers, cross_tiers, profile);
    // With no steps named, the whole plan of these tiers: a package without
    // a breadth step is tested through its own steps, whatever their names.
    for step in steps {
        command.args(["--step", step]);
    }
    command.arg("--json");
    command
}

fn run_plan(mut command: Command) -> Result<Plan, String> {
    let output = command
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
    let mut merged: BTreeMap<String, (String, String, bool)> = BTreeMap::new();
    for step in steps {
        for (key, value) in &step.env {
            if key == "CARGO_TARGET_DIR" {
                continue;
            }
            if let Some((first_step, first_value, first_optional)) = merged.get_mut(key) {
                if first_value != value {
                    match resolve_adapter_policy(key, first_value, *first_optional, value, step.optional) {
                        Some(true) => {
                            *first_step = step.id.clone();
                            *first_value = value.clone();
                            *first_optional = step.optional;
                        }
                        Some(false) => {}
                        None => {
                            return Err(format!(
                                "environment variable {key} differs between {first_step} and {}",
                                step.id
                            ));
                        }
                    }
                } else {
                    *first_optional &= step.optional;
                }
            } else {
                merged.insert(key.clone(), (step.id.clone(), value.clone(), step.optional));
            }
        }
    }
    Ok(merged.into_iter().map(|(key, (_, value, _))| (key, value)).collect())
}

/// Combines `ACACIA_GPU_TEST_ADAPTER` policies when one step accepts `"any"`
/// and another requires `"hardware"` or `"software"`: returns `Some(true)` to
/// take the second step's value, `Some(false)` to keep the first's, and `None`
/// for incompatible policies or any other variable.
fn resolve_adapter_policy(
    key: &str,
    first_value: &str,
    first_optional: bool,
    second_value: &str,
    second_optional: bool,
) -> Option<bool> {
    if key != "ACACIA_GPU_TEST_ADAPTER" {
        return None;
    }
    let is_strict = |value: &str| matches!(value, "hardware" | "software");
    match (first_value, second_value) {
        ("any", strict) if is_strict(strict) => Some(!second_optional),
        (strict, "any") if is_strict(strict) => Some(first_optional),
        _ => None,
    }
}

fn is_gpu_tier(tiers: &[String]) -> bool {
    tiers.iter().any(|tier| tier == "gpu")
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

/// The line naming the steps of `name` the engine profile leaves out, or
/// none when it leaves none out.
fn left_out_by_profile_line(name: &str, steps: &[(&str, &str)]) -> Option<String> {
    if steps.is_empty() {
        return None;
    }
    let steps: Vec<_> = steps.iter().map(|(id, reason)| format!("{id} ({reason})")).collect();
    Some(format!(
        "==> Left out by the engine profile, not run as tests of {name}: {}",
        steps.join(", ")
    ))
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
