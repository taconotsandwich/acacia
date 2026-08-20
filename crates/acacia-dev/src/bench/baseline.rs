use std::{
    collections::BTreeMap,
    env, fs,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use super::options::BaselineMode;

#[path = "baseline/aggregation.rs"]
mod aggregation;
#[path = "baseline/comparison.rs"]
mod comparison;

pub(super) use aggregation::Measurements;
use comparison::{compare, validate_confidence_interval};

const BASELINE_SCHEMA_VERSION: u32 = 3;
const DEFAULT_TARGET_DIR: &str = "target";
const IGNORED_CRITERION_DIRECTORIES: [&str; 3] = ["report", "base", "change"];

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct BaselineFile {
    schema_version: u32,
    cases: BTreeMap<String, BaselineCase>,
}

#[derive(Debug, Deserialize)]
struct BaselineHeader {
    schema_version: u32,
}

impl Default for BaselineFile {
    fn default() -> Self {
        Self {
            schema_version: BASELINE_SCHEMA_VERSION,
            cases: BTreeMap::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct BaselineCase {
    median_ns: f64,
    confidence_interval: MedianConfidenceInterval,
    spread_pct: f64,
    repeat_count: usize,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct MedianConfidenceInterval {
    lower_bound_ns: f64,
    upper_bound_ns: f64,
}

#[derive(Debug, Deserialize)]
struct CriterionEstimates {
    median: CriterionEstimate,
}

#[derive(Debug, Deserialize)]
struct CriterionEstimate {
    point_estimate: f64,
    confidence_interval: CriterionConfidenceInterval,
}

#[derive(Debug, Deserialize)]
struct CriterionConfidenceInterval {
    lower_bound: f64,
    upper_bound: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct CriterionMedian {
    median_ns: f64,
    confidence_interval: MedianConfidenceInterval,
}

#[derive(Debug, PartialEq)]
struct CriterionCase {
    id: String,
    measurement: CriterionMedian,
}

#[derive(Debug, PartialEq)]
struct CaseMedian {
    id: String,
    measurement: BaselineCase,
}

pub(super) fn apply(
    root: &Path,
    measurements: &Measurements,
    mode: BaselineMode,
    regression_threshold: f64,
    spread_bound: f64,
) -> Result<(), String> {
    let selected = measurements.aggregate()?;
    if selected.is_empty() {
        return Ok(());
    }
    let target_dir = cargo_target_dir(root);
    let path = baseline_path(&target_dir);
    match mode {
        BaselineMode::Record => record(&path, &selected),
        BaselineMode::Compare => compare(&path, &selected, regression_threshold, spread_bound),
    }
}

fn cargo_target_dir(root: &Path) -> PathBuf {
    match env::var_os("CARGO_TARGET_DIR") {
        Some(configured) => {
            let configured = PathBuf::from(configured);
            if configured.is_absolute() {
                configured
            } else {
                root.join(configured)
            }
        }
        None => root.join(DEFAULT_TARGET_DIR),
    }
}

fn baseline_path(target_dir: &Path) -> PathBuf {
    target_dir.join("acacia-dev/bench/baseline.json")
}

fn read_current_medians(target_dir: &Path) -> Result<BTreeMap<String, CriterionMedian>, String> {
    let mut roots = Vec::new();
    let direct = target_dir.join("criterion");
    if direct.is_dir() {
        roots.push(direct);
    }
    let mut children = read_directories(target_dir)?;
    children.sort();
    for child in children {
        let criterion = child.join("criterion");
        if criterion.is_dir() {
            roots.push(criterion);
        }
    }
    let mut medians = BTreeMap::new();
    for root in roots {
        walk_criterion_results(&root, &mut medians)?;
    }
    Ok(medians)
}

fn read_directories(path: &Path) -> Result<Vec<PathBuf>, String> {
    let entries = match fs::read_dir(path) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("read benchmark output {}: {error}", path.display())),
    };
    let mut directories = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|error| {
            format!("read benchmark output entry in {}: {error}", path.display())
        })?;
        let file_type = entry.file_type().map_err(|error| {
            format!(
                "inspect benchmark output {}: {error}",
                entry.path().display()
            )
        })?;
        if file_type.is_dir() {
            directories.push(entry.path());
        }
    }
    Ok(directories)
}

fn walk_criterion_results(
    directory: &Path,
    medians: &mut BTreeMap<String, CriterionMedian>,
) -> Result<(), String> {
    if directory
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| IGNORED_CRITERION_DIRECTORIES.contains(&name))
    {
        return Ok(());
    }
    let estimates = directory.join("new/estimates.json");
    if estimates.is_file() {
        let id = directory
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| {
                format!(
                    "Criterion result directory has no UTF-8 basename: {}",
                    directory.display()
                )
            })?
            .to_string();
        let median = read_median(&estimates)?;
        if medians.insert(id.clone(), median).is_some() {
            return Err(format!(
                "Criterion output contains more than one result for benchmark case '{id}'"
            ));
        }
        return Ok(());
    }
    let mut children = read_directories(directory)?;
    children.sort();
    for child in children {
        walk_criterion_results(&child, medians)?;
    }
    Ok(())
}

fn read_median(path: &Path) -> Result<CriterionMedian, String> {
    let text = fs::read_to_string(path)
        .map_err(|error| format!("read Criterion estimates {}: {error}", path.display()))?;
    let estimates: CriterionEstimates = serde_json::from_str(&text)
        .map_err(|error| format!("parse Criterion estimates {}: {error}", path.display()))?;
    let median = CriterionMedian {
        median_ns: estimates.median.point_estimate,
        confidence_interval: MedianConfidenceInterval {
            lower_bound_ns: estimates.median.confidence_interval.lower_bound,
            upper_bound_ns: estimates.median.confidence_interval.upper_bound,
        },
    };
    if !median.median_ns.is_finite() || median.median_ns <= 0.0 {
        return Err(format!(
            "Criterion median in {} must be finite and positive",
            path.display()
        ));
    }
    validate_confidence_interval(
        median.confidence_interval,
        &format!("Criterion median in {}", path.display()),
    )?;
    Ok(median)
}

fn select_medians(
    case_ids: &[String],
    current: &BTreeMap<String, CriterionMedian>,
) -> Result<Vec<CriterionCase>, String> {
    case_ids
        .iter()
        .map(|id| {
            let measurement = current.get(id).copied().ok_or_else(|| {
                format!("benchmark case '{id}' has no Criterion result; the benchmark did not run")
            })?;
            Ok(CriterionCase {
                id: id.clone(),
                measurement,
            })
        })
        .collect()
}

fn record(path: &Path, selected: &[CaseMedian]) -> Result<(), String> {
    let mut baseline = read_baseline_for_record(path)?;
    for case in selected {
        baseline.cases.insert(case.id.clone(), case.measurement);
    }
    write_baseline(path, &baseline)
}

fn read_baseline_for_record(path: &Path) -> Result<BaselineFile, String> {
    match fs::read_to_string(path) {
        Ok(text) => parse_baseline(path, &text),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(BaselineFile::default()),
        Err(error) => Err(format!(
            "read benchmark baseline {}: {error}",
            path.display()
        )),
    }
}

fn read_baseline_for_compare(path: &Path) -> Result<BaselineFile, String> {
    let text = fs::read_to_string(path).map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            format!(
                "benchmark baseline {} does not exist; record a baseline first",
                path.display()
            )
        } else {
            format!("read benchmark baseline {}: {error}", path.display())
        }
    })?;
    parse_baseline(path, &text)
}

fn parse_baseline(path: &Path, text: &str) -> Result<BaselineFile, String> {
    let header: BaselineHeader = serde_json::from_str(text)
        .map_err(|error| format!("parse benchmark baseline {}: {error}", path.display()))?;
    if header.schema_version != BASELINE_SCHEMA_VERSION {
        return Err(format!(
            "unsupported benchmark baseline schema {}; expected {}; remove the old baseline, then re-record it with --baseline record",
            header.schema_version, BASELINE_SCHEMA_VERSION
        ));
    }
    let baseline: BaselineFile = serde_json::from_str(text)
        .map_err(|error| format!("parse benchmark baseline {}: {error}", path.display()))?;
    Ok(baseline)
}

fn write_baseline(path: &Path, baseline: &BaselineFile) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| format!("benchmark baseline has no parent: {}", path.display()))?;
    fs::create_dir_all(parent).map_err(|error| {
        format!(
            "create benchmark baseline directory {}: {error}",
            parent.display()
        )
    })?;
    let mut text = serde_json::to_string_pretty(baseline)
        .map_err(|error| format!("serialize benchmark baseline: {error}"))?;
    text.push('\n');
    fs::write(path, text)
        .map_err(|error| format!("write benchmark baseline {}: {error}", path.display()))
}

#[cfg(test)]
#[path = "../tests/bench/baseline/mod.rs"]
mod tests;
