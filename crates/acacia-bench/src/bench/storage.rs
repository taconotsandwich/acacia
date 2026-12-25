//! Durable benchmark state lives outside `target`, so cleaning a build cannot
//! erase the reference needed to judge a regression. `ACACIA_BENCH_HOME` overrides
//! the absolute storage root; defaults are `%LOCALAPPDATA%/Acacia/bench` on Windows,
//! `~/Library/Application Support/Acacia/bench` on macOS, and
//! `$XDG_STATE_HOME/acacia/bench` (or `~/.local/state/acacia/bench`) elsewhere.
//! The Fedora runner mounts a persistent `acacia-bench-state` volume there.
//!
//! Each machine/store has `namespaces/<hash>/`, keyed by the worktree path and
//! optional `ACACIA_ATTEMPT`, so parallel worktrees and CI attempts do not replace
//! each other's latest results. Within a namespace, `prepared/target-<id>.json`
//! and `prepared/set-<selection>.json` point to retained `artifacts/`; `runs/` keeps
//! the latest `<selection>.json`, and `raw/<run-id>/` holds tool output. Mutable
//! `workspaces/<run-id>/` copies isolate execution from retained inputs.
//!
//! Named `baselines/<selection>/<name>.json`, pinned `baseline-inputs/<artifact-id>/`
//! and content-addressed `objects/` are shared across those namespaces in the same
//! store. A baseline freezes its measurement policy, environment, programs and
//! inputs; it is a reference for a machine/environment, not a portable score.
//! See the baseline module for promotion and source freshness rules.

#[path = "storage/baseline.rs"]
mod baseline;
pub(super) use baseline::missing_reason;
#[path = "storage/namespace.rs"]
pub(super) mod namespace;
#[path = "storage/program.rs"]
mod program;
pub(super) use program::Value as ProgramValue;
#[path = "storage/retention.rs"]
pub(super) mod retention;
use super::metrics::{Metric, Sample, Verdict};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ComparisonGate {
    All,
    LinuxInstructions,
}

impl ComparisonGate {
    pub(super) fn parse(value: Option<&str>) -> Result<Self, String> {
        match value {
            None | Some("all") => Ok(Self::All),
            Some("linux-instructions") => Ok(Self::LinuxInstructions),
            Some(value) => Err(format!(
                "unknown ACACIA_BENCH_GATE value '{value}'; expected all or linux-instructions"
            )),
        }
    }

    fn includes(self, metric: Metric, os: Option<&str>) -> Result<bool, String> {
        match self {
            Self::All => Ok(true),
            Self::LinuxInstructions => Ok(metric.instructions()
                && os.ok_or("Linux instruction gate requires a recorded operating system")? == "linux"),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(super) struct Program {
    pub target: String,
    pub executable: PathBuf,
    pub arguments: Vec<ProgramValue>,
    pub environment: BTreeMap<String, ProgramValue>,
    pub working_directory: PathBuf,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(super) struct Artifact {
    pub id: String,
    pub directory: PathBuf,
    pub provenance: String,
    pub fingerprint: BTreeMap<String, String>,
    pub programs: Vec<Program>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(super) struct Run {
    pub id: String,
    pub artifact: Artifact,
    pub samples: Vec<Sample>,
    pub reference: Option<Vec<Sample>>,
    pub baseline_name: Option<String>,
    pub sample_targets: BTreeMap<String, String>,
    pub absent: BTreeMap<String, String>,
}

#[derive(Debug, Deserialize, Serialize)]
struct Baseline {
    reason: String,
    history: Vec<(String, String)>,
    recorded_at: String,
    run: Run,
}

pub(super) fn home() -> Result<PathBuf, String> {
    let path = if let Some(value) = env::var_os("ACACIA_BENCH_HOME") {
        PathBuf::from(value)
    } else if cfg!(target_os = "windows") {
        PathBuf::from(env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA is unset")?).join("Acacia/bench")
    } else if cfg!(target_os = "macos") {
        PathBuf::from(env::var_os("HOME").ok_or("HOME is unset")?).join("Library/Application Support/Acacia/bench")
    } else {
        env::var_os("XDG_STATE_HOME")
            .map(PathBuf::from)
            .unwrap_or(PathBuf::from(env::var_os("HOME").ok_or("HOME is unset")?).join(".local/state"))
            .join("acacia/bench")
    };
    let path = validate_home(&path)?;
    fs::create_dir_all(&path).map_err(|e| format!("create {}: {e}", path.display()))?;
    Ok(path)
}

fn validate_home(path: &Path) -> Result<PathBuf, String> {
    use std::{io::ErrorKind, path::Component};

    if !path.is_absolute() {
        return Err("benchmark storage path must be absolute".into());
    }
    let contains_target = |value: &Path| {
        value.components().any(|component| {
            matches!(component, Component::Normal(name) if name == "target"
                || cfg!(windows) && name.to_string_lossy().eq_ignore_ascii_case("target"))
        })
    };
    if contains_target(path) {
        return Err("benchmark storage must stay outside target directories".into());
    }
    let mut resolved = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                resolved.pop();
            }
            Component::Prefix(_) | Component::RootDir => resolved.push(component.as_os_str()),
            Component::Normal(name) => {
                resolved.push(name);
                match fs::canonicalize(&resolved) {
                    Ok(canonical) => resolved = canonical,
                    Err(error) if error.kind() == ErrorKind::NotFound => {
                        // A dangling symlink must not hide a target directory that
                        // becomes available after validation.
                        if fs::symlink_metadata(&resolved).is_ok_and(|metadata| metadata.file_type().is_symlink()) {
                            return Err(format!(
                                "benchmark storage contains a dangling symlink: {}",
                                resolved.display()
                            ));
                        }
                    }
                    Err(error) => {
                        return Err(format!("resolve benchmark storage {}: {error}", resolved.display()));
                    }
                }
            }
        }
    }
    if contains_target(&resolved) {
        return Err("benchmark storage must stay outside target directories".into());
    }
    Ok(resolved)
}

pub(super) fn identity() -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock before epoch");
    identity_of(now.as_nanos(), std::process::id())
}

/// As long for every `process`: a measured program lies under this name, and
/// the length of its path alone moves its heap, and with it what an allocation
/// costs.
fn identity_of(nanoseconds: u128, process: u32) -> String {
    format!("{nanoseconds}-{process:010}")
}

pub(super) fn write(path: &Path, value: &impl Serialize) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| format!("storage {} has no parent", path.display()))?;
    fs::create_dir_all(parent).map_err(|e| format!("create storage directory {}: {e}", parent.display()))?;
    let temporary = path.with_extension(format!("{}.tmp", identity()));
    fs::write(
        &temporary,
        serde_json::to_vec_pretty(value).map_err(|e| format!("serialize {}: {e}", path.display()))?,
    )
    .map_err(|e| format!("write {}: {e}", temporary.display()))?;
    fs::rename(&temporary, path).map_err(|e| format!("publish {}: {e}", path.display()))
}

pub(super) fn publish_run(home: &Path, selection: &str, run: &Run) -> Result<PathBuf, String> {
    let latest = home.join("runs").join(format!("{selection}.json"));
    write(&latest, run)?;
    retention::prune(home)?;
    Ok(latest)
}

pub(super) fn read<T: for<'de> Deserialize<'de>>(path: &Path) -> Result<T, String> {
    serde_json::from_slice(&fs::read(path).map_err(|e| format!("read {}: {e}", path.display()))?)
        .map_err(|e| format!("parse {}: {e}", path.display()))
}

pub(super) fn baseline_path(home: &Path, selection: &str, name: &str) -> PathBuf {
    namespace::global(home)
        .join("baselines")
        .join(selection)
        .join(format!("{name}.json"))
}
fn read_baseline(path: &Path) -> Result<Baseline, String> {
    let baseline: Baseline = read(path)?;
    if baseline.reason.trim().is_empty() {
        return Err(format!("baseline {} has an empty reason", path.display()));
    }
    Ok(baseline)
}

/// The baseline `name` that judges `targets`, measured as `selection`: the
/// selection's own or, when it has none, the newest of that name another
/// selection recorded for any of them, narrowed to them. One baseline of a
/// whole set so serves a run of a single target.
fn find_baseline(
    home: &Path,
    selection: &str,
    name: &str,
    targets: &BTreeSet<String>,
) -> Result<Option<Baseline>, String> {
    let own = baseline_path(home, selection, name);
    if own.is_file() {
        return read_baseline(&own).map(Some);
    }
    let file = format!("{name}.json");
    let mut newest: Option<(PathBuf, Baseline)> = None;
    for path in retention::manifests(&namespace::global(home).join("baselines"), true)? {
        if path.file_name().is_none_or(|found| found != file.as_str()) {
            continue;
        }
        let mut baseline = read_baseline(&path)?;
        narrow(&mut baseline.run, targets);
        if (!baseline.run.samples.is_empty() || !baseline.run.absent.is_empty())
            && newest
                .as_ref()
                .is_none_or(|(_, previous)| baseline.recorded_at > previous.recorded_at)
        {
            newest = Some((path, baseline));
        }
    }
    Ok(newest.map(|(path, baseline)| {
        println!("BASELINE {selection}: {}", path.display());
        baseline
    }))
}

/// Leaves of `run` only what belongs to `targets`.
fn narrow(run: &mut Run, targets: &BTreeSet<String>) {
    let owners = &run.sample_targets;
    let kept = |sample: &str| owners.get(sample).is_some_and(|target| targets.contains(target));
    run.samples.retain(|sample| kept(&sample.id));
    run.absent
        .retain(|key, _| key.rsplit_once(':').is_some_and(|(sample, _)| kept(sample)));
    run.artifact
        .programs
        .retain(|program| targets.contains(&program.target));
}

pub(super) fn reference_run(
    home: &Path,
    selection: &str,
    name: &str,
    targets: &BTreeSet<String>,
) -> Result<Option<Run>, String> {
    let _shared = namespace::reserve_shared(&namespace::global(home))?;
    let Some(Baseline { mut run, .. }) = find_baseline(home, selection, name, targets)? else {
        println!("NO BASELINE YET {selection}: {name}");
        return Ok(None);
    };
    for (sample, reason) in &run.absent {
        println!("NO BASELINE YET {sample}: {reason}; re-run without --baseline, then set the baseline");
    }
    let destination = home.join("artifacts").join(format!("reference-{}", run.artifact.id));
    super::prepare::cache::pin_at(&mut run.artifact, &destination)?;
    Ok(Some(run))
}

fn validate_sample_targets(run: &Run) -> Result<(), String> {
    for sample in run.samples.iter().chain(run.reference.iter().flatten()) {
        if !run.sample_targets.contains_key(&sample.id) {
            return Err(format!("{} has no benchmark target identity", sample.id));
        }
    }
    Ok(())
}

/// How many samples a comparison judged, and how many it could not.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Judged {
    pub conclusive: usize,
    pub inconclusive: usize,
}

impl Judged {
    /// Fails a comparison that judged nothing: without a regression it would
    /// pass, though it says nothing about the candidate.
    pub(super) fn gate(&self) -> Result<(), String> {
        println!("GATE judged={} not judged={}", self.conclusive, self.inconclusive);
        if self.conclusive == 0 {
            Err("no sample could be judged against the baseline; record it again on this machine".into())
        } else {
            Ok(())
        }
    }
}

/// Fails when no baseline `name` holds any of `targets`, measured as `selection`.
pub(super) fn require_baseline(
    home: &Path,
    selection: &str,
    name: &str,
    targets: &BTreeSet<String>,
) -> Result<(), String> {
    find_baseline(home, selection, name, targets)?
        .map(|_| ())
        .ok_or_else(|| {
            format!(
                "this machine has no baseline {name} of {selection}; record one with \
             `just bench record {selection} --baseline {name} --reason '<commit and why>'`"
            )
        })
}

/// Judges the latest run of `selection` against the baseline `name`, or saves
/// it as that baseline when a `reason` is given.
pub(super) fn judge_run(
    home: &Path,
    selection: &str,
    provenance: &str,
    name: &str,
    reason: Option<&str>,
    gate: ComparisonGate,
) -> Result<Judged, String> {
    let _reservation = retention::reserve(home)?;
    let mut run: Run = read(&home.join("runs").join(format!("{selection}.json")))?;
    if run.artifact.provenance != provenance {
        return Err("benchmark results source changed; build and run the current source first".into());
    }
    if run.samples.is_empty() {
        return Err("latest benchmark attempt has no completed measurements".into());
    }
    validate_sample_targets(&run)?;
    if let Some(reason) = reason {
        baseline::set_baseline(home, &baseline_path(home, selection, name), run, reason)?;
        return Ok(Judged::default());
    }
    let targets = run.sample_targets.values().cloned().collect();
    let Some(baseline) = find_baseline(home, selection, name, &targets)? else {
        let mut failed = false;
        for sample in &run.samples {
            match super::metrics::absolute(sample)? {
                Some(Verdict::Failed(reason)) => {
                    println!("FAILED {} ({:?}): {reason}", sample.id, sample.metric);
                    failed = true;
                }
                Some(Verdict::Regression) => {
                    println!("LIMIT {} ({:?})", sample.id, sample.metric);
                    failed = true;
                }
                _ => println!("NO BASELINE YET {} ({:?}): {name}", sample.id, sample.metric),
            }
        }
        return if failed {
            Err("benchmark workload failed or absolute limit breached".into())
        } else {
            Ok(Judged {
                conclusive: 0,
                inconclusive: run.samples.len(),
            })
        };
    };
    validate_sample_targets(&baseline.run)?;
    for sample in &mut run.samples {
        let target = &run.sample_targets[&sample.id];
        if let Some(reason) = environment_difference(&run.artifact, &baseline.run.artifact, target, true) {
            disqualify_environment(sample, &reason);
        }
    }
    for previous in &baseline.run.samples {
        let present = run
            .samples
            .iter()
            .any(|sample| sample.id == previous.id && sample.metric == previous.metric);
        let represented_absence = run.samples.iter().any(|sample| {
            sample.values.is_empty()
                && (sample.inconclusive.is_some() || sample.failed.is_some())
                && run.sample_targets.get(&sample.id) == baseline.run.sample_targets.get(&previous.id)
                && (sample.id == previous.id || previous.id.starts_with(&format!("{}.", sample.id)))
        });
        if !present && !represented_absence {
            return Err(format!(
                "{} ({:?}) disappeared from current results",
                previous.id, previous.metric
            ));
        }
    }
    let mut failed = false;
    let mut inconclusive = 0;
    let mut advisory = 0;
    let mut workload_failed = false;
    let os = run.artifact.fingerprint.get("os").map(String::as_str);
    let comparisons = run
        .samples
        .iter()
        .map(|current| Ok((current, sample_verdict(current, &run, &baseline, name)?)))
        .collect::<Result<Vec<_>, String>>()?;
    for (current, verdict) in comparisons {
        let moved = super::metrics::movement(compared_reference(current, &run, &baseline, name), current);
        match verdict {
            Verdict::Failed(reason) => {
                workload_failed = true;
                failed = true;
                println!("FAILED {} ({:?}): {reason}", current.id, current.metric);
            }
            Verdict::Pass => println!("PASS {} ({:?}){moved}", current.id, current.metric),
            Verdict::Regression => {
                if super::metrics::absolute(current)? == Some(Verdict::Regression)
                    || gate.includes(current.metric.clone(), os)?
                {
                    failed = true;
                    println!("REGRESSION {} ({:?}){moved}", current.id, current.metric);
                } else {
                    advisory += 1;
                    println!("ADVISORY REGRESSION {} ({:?}){moved}", current.id, current.metric);
                }
            }
            Verdict::Inconclusive(reason) => {
                inconclusive += 1;
                println!("INCONCLUSIVE {} ({:?}){moved}: {reason}", current.id, current.metric);
            }
        }
    }
    println!(
        "baseline reason: {}; inconclusive={inconclusive}; advisory={advisory}",
        baseline.reason
    );
    if failed {
        Err(if workload_failed {
            "benchmark workload failed"
        } else {
            "benchmark regression"
        }
        .into())
    } else {
        Ok(Judged {
            conclusive: run.samples.len() - inconclusive,
            inconclusive,
        })
    }
}

pub(super) fn disqualify_environment(sample: &mut Sample, reason: &str) {
    sample.inconclusive = Some(match sample.inconclusive.take() {
        Some(previous) if !previous.contains(reason) => format!("{reason}; {previous}"),
        Some(previous) => previous,
        None => reason.to_owned(),
    });
}

pub(super) fn environment_difference(
    candidate: &Artifact,
    baseline: &Artifact,
    target: &str,
    runtime: bool,
) -> Option<String> {
    let relevant = |key: &str| {
        if !runtime && key.starts_with("runtime.") {
            return false;
        }
        !["runtime.", "tool.", "capability."]
            .iter()
            .any(|prefix| key.starts_with(prefix))
            || owned_field(key, target)
    };
    candidate
        .fingerprint
        .keys()
        .chain(baseline.fingerprint.keys())
        .filter(|key| relevant(key))
        .find(|key| candidate.fingerprint.get(*key) != baseline.fingerprint.get(*key))
        .map(|key| {
            format!(
                "{target}: environment differs at {key}: baseline={:?}, current={:?}",
                baseline.fingerprint.get(key),
                candidate.fingerprint.get(key)
            )
        })
}

pub(super) fn target_prefix(namespace: &str, target: &str) -> String {
    format!("{namespace}.{}.", target.replace('.', "%2E"))
}

fn owned_field(field: &str, target: &str) -> bool {
    ["runtime", "tool", "capability"]
        .iter()
        .any(|prefix| field.starts_with(&target_prefix(prefix, target)))
}

fn sample_verdict(current: &Sample, run: &Run, baseline: &Baseline, name: &str) -> Result<Verdict, String> {
    if let Some(verdict) = super::metrics::absolute(current)? {
        return Ok(verdict);
    }
    let paired = paired_reference(current, run, name);
    if let Some(reference) = paired
        && super::metrics::absolute(reference)?.is_some()
    {
        let reason = reference.failed.as_ref().map_or_else(
            || "LIMIT: absolute bound breached".into(),
            |reason| format!("FAILED: {reason}"),
        );
        return Ok(Verdict::Inconclusive(format!(
            "reference {} ({:?}) {reason}",
            reference.id, reference.metric
        )));
    }
    if !baseline
        .run
        .samples
        .iter()
        .any(|sample| sample.id == current.id && sample.metric == current.metric)
    {
        return Ok(Verdict::Inconclusive(baseline::missing_reason(&baseline.run, current)));
    }
    Ok(if let Some(reason) = &current.inconclusive {
        Verdict::Inconclusive(reason.clone())
    } else if current.metric.paired() {
        match paired {
            Some(previous) => super::metrics::compare(previous, current)?,
            None => Verdict::Inconclusive(current.inconclusive.clone().unwrap_or_else(|| {
                format!("time measurements require a freshly paired reference for baseline {name}")
            })),
        }
    } else {
        let previous = baseline
            .run
            .samples
            .iter()
            .find(|sample| sample.id == current.id && sample.metric == current.metric)
            .ok_or_else(|| format!("{} ({:?}) absent from baseline", current.id, current.metric))?;
        super::metrics::compare(previous, current)?
    })
}

/// The sample a verdict on `current` is judged against: the reference run
/// beside it for a paired metric, the baseline's stored sample otherwise.
fn compared_reference<'a>(current: &Sample, run: &'a Run, baseline: &'a Baseline, name: &str) -> Option<&'a Sample> {
    if current.metric.paired() {
        paired_reference(current, run, name)
    } else {
        baseline
            .run
            .samples
            .iter()
            .find(|sample| sample.id == current.id && sample.metric == current.metric)
    }
}

/// The lines `show` prints for the latest run of `selection` in the
/// namespace `home`: where it is stored, each measured value, then every
/// sample that failed or is inconclusive and every absent target.
pub(super) fn latest_run_lines(home: &Path, selection: &str) -> Result<Vec<String>, String> {
    let path = home.join("runs").join(format!("{selection}.json"));
    if !path.is_file() {
        return Err(format!(
            "no run of {selection} is saved for this worktree; run it first"
        ));
    }
    let run: Run = read(&path)?;
    let mut lines = vec![format!("RESULT {}", path.display())];
    lines.extend(run.samples.iter().filter_map(super::metrics::value_line));
    for sample in &run.samples {
        if let Some(reason) = &sample.failed {
            lines.push(format!("FAILED {} ({:?}): {reason}", sample.id, sample.metric));
        } else if let Some(reason) = &sample.inconclusive {
            lines.push(format!("INCONCLUSIVE {} ({:?}): {reason}", sample.id, sample.metric));
        }
    }
    lines.extend(
        run.absent
            .iter()
            .map(|(sample, reason)| format!("ABSENT {sample}: {reason}")),
    );
    Ok(lines)
}

fn paired_reference<'a>(current: &Sample, run: &'a Run, name: &str) -> Option<&'a Sample> {
    run.reference
        .as_ref()
        .filter(|_| run.baseline_name.as_deref() == Some(name))
        .and_then(|samples| {
            samples
                .iter()
                .find(|sample| sample.id == current.id && sample.metric == current.metric)
        })
}

#[cfg(test)]
#[path = "../tests/bench/storage.rs"]
mod tests;
