#[path = "storage/retention.rs"]
pub(super) mod retention;
use super::metrics::{Metric, Sample, Verdict};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    env, fs,
    io::Write,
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
            Self::LinuxInstructions => Ok(metric == Metric::Instructions
                && os.ok_or("Linux instruction gate requires a recorded operating system")?
                    == "linux"),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(super) struct Program {
    pub target: String,
    pub executable: PathBuf,
    pub arguments: Vec<String>,
    pub environment: BTreeMap<String, String>,
    pub working_directory: PathBuf,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(super) struct Artifact {
    pub id: String,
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
    #[serde(default)]
    pub absent: BTreeMap<String, String>,
}

#[derive(Debug, Deserialize, Serialize)]
struct Baseline {
    reason: String,
    #[serde(default)]
    history: Vec<(String, String)>,
    recorded_at: String,
    run: Run,
}

pub(super) fn home() -> Result<PathBuf, String> {
    let path = if let Some(value) = env::var_os("ACACIA_BENCH_HOME") {
        PathBuf::from(value)
    } else if cfg!(target_os = "windows") {
        PathBuf::from(env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA is unset")?)
            .join("Acacia/bench")
    } else if cfg!(target_os = "macos") {
        PathBuf::from(env::var_os("HOME").ok_or("HOME is unset")?)
            .join("Library/Application Support/Acacia/bench")
    } else {
        env::var_os("XDG_STATE_HOME")
            .map(PathBuf::from)
            .unwrap_or(
                PathBuf::from(env::var_os("HOME").ok_or("HOME is unset")?).join(".local/state"),
            )
            .join("acacia/bench")
    };
    let path = validate_home(&path)?;
    fs::create_dir_all(&path).map_err(|e| e.to_string())?;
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
                        if fs::symlink_metadata(&resolved)
                            .is_ok_and(|metadata| metadata.file_type().is_symlink())
                        {
                            return Err(format!(
                                "benchmark storage contains a dangling symlink: {}",
                                resolved.display()
                            ));
                        }
                    }
                    Err(error) => {
                        return Err(format!(
                            "resolve benchmark storage {}: {error}",
                            resolved.display()
                        ));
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
    format!(
        "{}-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock before epoch")
            .as_nanos(),
        std::process::id()
    )
}

pub(super) fn write(path: &Path, value: &impl Serialize) -> Result<(), String> {
    let parent = path.parent().ok_or("storage path has no parent")?;
    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let temporary = path.with_extension(format!("{}.tmp", identity()));
    fs::write(
        &temporary,
        serde_json::to_vec_pretty(value).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    fs::rename(&temporary, path).map_err(|e| format!("publish {}: {e}", path.display()))
}

pub(super) fn publish_run(home: &Path, selection: &str, run: &Run) -> Result<PathBuf, String> {
    let history = home.join("history");
    fs::create_dir_all(&history).map_err(|error| error.to_string())?;
    let snapshot = history.join(format!("{}.json", run.id));
    let bytes = serde_json::to_vec_pretty(run).map_err(|error| error.to_string())?;
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&snapshot)
        .map_err(|error| format!("create immutable history {}: {error}", snapshot.display()))?;
    file.write_all(&bytes)
        .map_err(|error| format!("write history {}: {error}", snapshot.display()))?;
    file.sync_all().map_err(|error| error.to_string())?;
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
    home.join("baselines")
        .join(selection)
        .join(format!("{name}.json"))
}
fn read_baseline(home: &Path, selection: &str, name: &str) -> Result<Baseline, String> {
    let path = baseline_path(home, selection, name);
    let baseline: Baseline = read(&path)?;
    if baseline.reason.trim().is_empty() {
        return Err(format!("baseline {} has an empty reason", path.display()));
    }
    Ok(baseline)
}

pub(super) fn baseline_run(home: &Path, selection: &str, name: &str) -> Result<Run, String> {
    Ok(read_baseline(home, selection, name)?.run)
}

fn validate_sample_targets(run: &Run) -> Result<(), String> {
    for sample in run.samples.iter().chain(run.reference.iter().flatten()) {
        if !run.sample_targets.contains_key(&sample.id) {
            return Err(format!("{} has no benchmark target identity", sample.id));
        }
    }
    Ok(())
}

pub(super) fn compare_run(
    home: &Path,
    selection: &str,
    provenance: &str,
    name: &str,
    reason: Option<&str>,
    gate: ComparisonGate,
) -> Result<bool, String> {
    let _reservation = retention::reserve(home)?;
    let mut run: Run = read(&home.join("runs").join(format!("{selection}.json")))?;
    if run.artifact.provenance != provenance {
        return Err(
            "benchmark results source changed; build and run the current source first".into(),
        );
    }
    if run.samples.is_empty() {
        return Err("latest benchmark attempt has no completed measurements".into());
    }
    validate_sample_targets(&run)?;
    let path = baseline_path(home, selection, name);
    if let Some(reason) = reason {
        if reason.trim().is_empty() {
            return Err("baseline reason must not be empty".into());
        }
        let mut conclusive = Vec::new();
        for sample in &run.samples {
            if super::metrics::absolute(sample)? == Some(Verdict::Regression) {
                return Err(format!(
                    "cannot set baseline: absolute limit breached for {} ({:?})",
                    sample.id, sample.metric
                ));
            }
            match super::metrics::compare(sample, sample)? {
                Verdict::Pass => conclusive.push(sample.clone()),
                Verdict::Inconclusive(reason) => {
                    run.absent
                        .insert(format!("{}:{:?}", sample.id, sample.metric), reason);
                }
                Verdict::Regression => unreachable!("absolute bounds checked above"),
            }
        }
        run.samples = conclusive;
        let targets: std::collections::BTreeSet<_> = run
            .samples
            .iter()
            .filter_map(|sample| run.sample_targets.get(&sample.id))
            .cloned()
            .collect();
        run.artifact
            .programs
            .retain(|program| targets.contains(&program.target));
        run.artifact.fingerprint.retain(|key, _| {
            !["runtime.", "tool.", "capability."]
                .iter()
                .any(|prefix| key.starts_with(prefix))
                || targets.iter().any(|target| owned_field(key, target))
        });
        run.reference = None;
        write(
            &path,
            &Baseline {
                history: {
                    let mut history = if path.is_file() {
                        let old: Baseline = read(&path)?;
                        let mut history = old.history;
                        history.push((old.recorded_at, old.reason));
                        history
                    } else {
                        Vec::new()
                    };
                    if history.len() > 10 {
                        history.drain(..history.len() - 10);
                    }
                    history
                },
                reason: reason.to_owned(),
                recorded_at: identity(),
                run,
            },
        )?;
        retention::prune(home)?;
        println!("BASELINE {} reason={reason}", path.display());
        return Ok(false);
    }
    if !path.is_file() {
        for sample in &run.samples {
            if super::metrics::absolute(sample)? == Some(Verdict::Regression) {
                return Err(format!(
                    "absolute limit breached: {} ({:?})",
                    sample.id, sample.metric
                ));
            }
            println!(
                "NO BASELINE YET {} ({:?}): {name}",
                sample.id, sample.metric
            );
        }
        return Ok(true);
    }
    let baseline = read_baseline(home, selection, name)?;
    validate_sample_targets(&baseline.run)?;
    let mut missing_runtime = Vec::new();
    for (key, value) in &baseline.run.artifact.fingerprint {
        match run.artifact.fingerprint.get(key) {
            Some(current) if current == value => {}
            None if ["runtime.", "tool.", "capability."]
                .iter()
                .any(|prefix| key.starts_with(prefix)) =>
            {
                missing_runtime.push(key)
            }
            current => {
                return Err(format!(
                    "baseline environment differs at {key}: baseline={value:?}, current={current:?}"
                ));
            }
        }
    }
    for key in missing_runtime {
        let target = run
            .sample_targets
            .values()
            .filter(|target| owned_field(key, target))
            .max_by_key(|target| target.len())
            .ok_or_else(|| format!("target environment field {key} has no benchmark target"))?;
        let reason = format!("runtime context missing for target {target}: {key}");
        for sample in run
            .samples
            .iter_mut()
            .chain(run.reference.iter_mut().flatten())
        {
            if run.sample_targets.get(&sample.id) == Some(target) {
                sample.inconclusive.get_or_insert_with(|| reason.clone());
            }
        }
    }
    for previous in &baseline.run.samples {
        let present = run
            .samples
            .iter()
            .any(|sample| sample.id == previous.id && sample.metric == previous.metric);
        let unavailable = run.samples.iter().any(|sample| {
            sample.values.is_empty()
                && sample.inconclusive.is_some()
                && (sample.id == previous.id || previous.id.starts_with(&format!("{}.", sample.id)))
        });
        if !present && !unavailable {
            return Err(format!(
                "{} ({:?}) disappeared from current results",
                previous.id, previous.metric
            ));
        }
    }
    let mut failed = false;
    let mut inconclusive = 0;
    let mut advisory = 0;
    let os = run.artifact.fingerprint.get("os").map(String::as_str);
    let comparisons = run
        .samples
        .iter()
        .map(|current| Ok((current, sample_verdict(current, &run, &baseline, name)?)))
        .collect::<Result<Vec<_>, String>>()?;
    for (current, verdict) in comparisons {
        match verdict {
            Verdict::Pass => println!("PASS {} ({:?})", current.id, current.metric),
            Verdict::Regression => {
                if super::metrics::absolute(current)? == Some(Verdict::Regression)
                    || gate.includes(current.metric, os)?
                {
                    failed = true;
                    println!("REGRESSION {} ({:?})", current.id, current.metric);
                } else {
                    advisory += 1;
                    println!("ADVISORY REGRESSION {} ({:?})", current.id, current.metric);
                }
            }
            Verdict::Inconclusive(reason) => {
                inconclusive += 1;
                println!(
                    "INCONCLUSIVE {} ({:?}): {reason}",
                    current.id, current.metric
                );
            }
        }
    }
    println!(
        "baseline reason: {}; inconclusive={inconclusive}; advisory={advisory}",
        baseline.reason
    );
    if failed {
        Err("benchmark regression".into())
    } else {
        Ok(inconclusive > 0)
    }
}

fn owned_field(field: &str, target: &str) -> bool {
    ["runtime", "tool", "capability"]
        .iter()
        .any(|prefix| field.starts_with(&format!("{prefix}.{target}.")))
}

fn sample_verdict(
    current: &Sample,
    run: &Run,
    baseline: &Baseline,
    name: &str,
) -> Result<Verdict, String> {
    if let Some(verdict) = super::metrics::absolute(current)? {
        return Ok(verdict);
    }
    if !baseline
        .run
        .samples
        .iter()
        .any(|sample| sample.id == current.id && sample.metric == current.metric)
    {
        return Ok(Verdict::Inconclusive(format!(
            "no baseline yet for {} ({:?})",
            current.id, current.metric
        )));
    }
    Ok(if let Some(reason) = &current.inconclusive {
        Verdict::Inconclusive(reason.clone())
    } else if matches!(current.metric, Metric::Nanoseconds | Metric::GpuNanoseconds) {
        let previous = run
            .reference
            .as_ref()
            .filter(|_| run.baseline_name.as_deref() == Some(name))
            .and_then(|samples| {
                samples
                    .iter()
                    .find(|sample| sample.id == current.id && sample.metric == current.metric)
            });
        match previous {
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

#[cfg(test)]
#[path = "../tests/bench/storage.rs"]
mod tests;
