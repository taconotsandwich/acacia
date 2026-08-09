use std::{
    collections::BTreeMap,
    env, fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use super::options::BaselineMode;

const BASELINE_SCHEMA_VERSION: u32 = 1;
const DEFAULT_TARGET_DIR: &str = "target";
const IGNORED_CRITERION_DIRECTORIES: [&str; 3] = ["report", "base", "change"];

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct BaselineFile {
    schema_version: u32,
    cases: BTreeMap<String, BaselineCase>,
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
}

#[derive(Debug, Deserialize)]
struct CriterionEstimates {
    median: CriterionEstimate,
}

#[derive(Debug, Deserialize)]
struct CriterionEstimate {
    point_estimate: f64,
}

#[derive(Debug, PartialEq)]
struct CaseMedian {
    id: String,
    median_ns: f64,
}

struct Comparison {
    id: String,
    baseline_ns: f64,
    current_ns: f64,
    delta_percent: f64,
}

pub(super) fn apply(
    root: &Path,
    case_ids: &[String],
    mode: BaselineMode,
    regression_threshold: f64,
) -> Result<(), String> {
    if case_ids.is_empty() {
        return Ok(());
    }
    let target_dir = cargo_target_dir(root);
    let current = read_current_medians(&target_dir)?;
    let selected = select_medians(case_ids, &current)?;
    let path = baseline_path(&target_dir);
    match mode {
        BaselineMode::Record => record(&path, &selected),
        BaselineMode::Compare => compare(&path, &selected, regression_threshold),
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

fn read_current_medians(target_dir: &Path) -> Result<BTreeMap<String, f64>, String> {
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
    medians: &mut BTreeMap<String, f64>,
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
        let median_ns = read_median(&estimates)?;
        if medians.insert(id.clone(), median_ns).is_some() {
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

fn read_median(path: &Path) -> Result<f64, String> {
    let text = fs::read_to_string(path)
        .map_err(|error| format!("read Criterion estimates {}: {error}", path.display()))?;
    let estimates: CriterionEstimates = serde_json::from_str(&text)
        .map_err(|error| format!("parse Criterion estimates {}: {error}", path.display()))?;
    let median_ns = estimates.median.point_estimate;
    if !median_ns.is_finite() || median_ns <= 0.0 {
        return Err(format!(
            "Criterion median in {} must be finite and positive",
            path.display()
        ));
    }
    Ok(median_ns)
}

fn select_medians(
    case_ids: &[String],
    current: &BTreeMap<String, f64>,
) -> Result<Vec<CaseMedian>, String> {
    case_ids
        .iter()
        .map(|id| {
            let median_ns = current.get(id).copied().ok_or_else(|| {
                format!("benchmark case '{id}' has no Criterion result; the benchmark did not run")
            })?;
            Ok(CaseMedian {
                id: id.clone(),
                median_ns,
            })
        })
        .collect()
}

fn record(path: &Path, selected: &[CaseMedian]) -> Result<(), String> {
    let mut baseline = read_baseline_for_record(path)?;
    for case in selected {
        baseline.cases.insert(
            case.id.clone(),
            BaselineCase {
                median_ns: case.median_ns,
            },
        );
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
    let baseline: BaselineFile = serde_json::from_str(text)
        .map_err(|error| format!("parse benchmark baseline {}: {error}", path.display()))?;
    if baseline.schema_version != BASELINE_SCHEMA_VERSION {
        return Err(format!(
            "unsupported benchmark baseline schema {}; expected {}",
            baseline.schema_version, BASELINE_SCHEMA_VERSION
        ));
    }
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

fn compare(path: &Path, selected: &[CaseMedian], threshold: f64) -> Result<(), String> {
    let baseline = read_baseline_for_compare(path)?;
    let comparisons = selected
        .iter()
        .map(|case| {
            let baseline_ns = baseline
                .cases
                .get(&case.id)
                .ok_or_else(|| {
                    format!(
                        "benchmark case '{}' is absent from the baseline; record a baseline first",
                        case.id
                    )
                })?
                .median_ns;
            if !baseline_ns.is_finite() || baseline_ns <= 0.0 {
                return Err(format!(
                    "benchmark baseline case '{}' must have a finite, positive median",
                    case.id
                ));
            }
            Ok(Comparison {
                id: case.id.clone(),
                baseline_ns,
                current_ns: case.median_ns,
                delta_percent: delta_percentage(baseline_ns, case.median_ns),
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    for comparison in &comparisons {
        println!(
            "CASE {} baseline={}ns current={}ns delta={:+.2}%",
            comparison.id, comparison.baseline_ns, comparison.current_ns, comparison.delta_percent
        );
    }
    let regressions = comparisons
        .iter()
        .filter(|comparison| {
            exceeds_threshold(comparison.baseline_ns, comparison.current_ns, threshold)
        })
        .collect::<Vec<_>>();
    for regression in &regressions {
        println!(
            "REGRESSION {} {:+.2}% exceeds {}%",
            regression.id, regression.delta_percent, threshold
        );
    }
    io::stdout()
        .flush()
        .map_err(|error| format!("flush benchmark comparison output: {error}"))?;
    if regressions.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "{} benchmark case(s) regressed beyond {}%",
            regressions.len(),
            threshold
        ))
    }
}

fn delta_percentage(baseline_ns: f64, current_ns: f64) -> f64 {
    (current_ns - baseline_ns) / baseline_ns * 100.0
}

fn exceeds_threshold(baseline_ns: f64, current_ns: f64, threshold: f64) -> bool {
    current_ns > baseline_ns * (1.0 + threshold / 100.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_estimates(path: &Path, median_ns: f64) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(
            path,
            format!(r#"{{"median":{{"point_estimate":{median_ns}}}}}"#),
        )
        .unwrap();
    }

    #[test]
    fn criterion_estimates_are_indexed_by_leaf_basename() {
        let target = tempfile::tempdir().unwrap();
        let direct = target
            .path()
            .join("criterion/group/ecs.change-readers.0/new/estimates.json");
        let targeted = target.path().join(
            "x86_64-unknown-linux-gnu/criterion/group/transform.deep-chain-8192.2d/new/estimates.json",
        );
        write_estimates(&direct, 12_345.6);
        write_estimates(&targeted, 98_765.4);

        assert_eq!(read_median(&direct).unwrap(), 12_345.6);
        assert_eq!(
            read_current_medians(target.path()).unwrap(),
            BTreeMap::from([
                ("ecs.change-readers.0".to_string(), 12_345.6),
                ("transform.deep-chain-8192.2d".to_string(), 98_765.4),
            ])
        );
    }

    #[test]
    fn delta_percentage_is_negative_for_an_improvement() {
        assert_eq!(delta_percentage(100.0, 90.0), -10.0);
        assert_eq!(delta_percentage(100.0, 140.0), 40.0);
    }

    #[test]
    fn threshold_boundary_is_not_a_regression() {
        assert!(!exceeds_threshold(100.0, 105.0, 5.0));
        assert!(!exceeds_threshold(1.0, 1.05, 5.0));
        assert!(exceeds_threshold(100.0, 105.01, 5.0));
    }

    #[test]
    fn record_merges_with_an_existing_baseline() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("acacia-dev/bench/baseline.json");
        let existing = BaselineFile {
            schema_version: BASELINE_SCHEMA_VERSION,
            cases: BTreeMap::from([(
                "unrelated.case".to_string(),
                BaselineCase { median_ns: 10.0 },
            )]),
        };
        write_baseline(&path, &existing).unwrap();

        record(
            &path,
            &[CaseMedian {
                id: "selected.case".to_string(),
                median_ns: 20.0,
            }],
        )
        .unwrap();

        let merged = read_baseline_for_compare(&path).unwrap();
        assert_eq!(merged.cases["unrelated.case"].median_ns, 10.0);
        assert_eq!(merged.cases["selected.case"].median_ns, 20.0);
    }

    #[test]
    fn missing_case_errors_name_the_case_and_recovery() {
        let missing = "ecs.change-readers.0".to_string();
        let error = select_medians(&[missing.clone()], &BTreeMap::new()).unwrap_err();
        assert_eq!(
            error,
            "benchmark case 'ecs.change-readers.0' has no Criterion result; the benchmark did not run"
        );

        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("baseline.json");
        write_baseline(&path, &BaselineFile::default()).unwrap();
        let selected = [CaseMedian {
            id: missing,
            median_ns: 20.0,
        }];
        let error = compare(&path, &selected, 5.0).unwrap_err();
        assert_eq!(
            error,
            "benchmark case 'ecs.change-readers.0' is absent from the baseline; record a baseline first"
        );
    }
}
