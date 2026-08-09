use std::{
    collections::BTreeMap,
    env, fs,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use super::options::BaselineMode;

#[path = "baseline/comparison.rs"]
mod comparison;

use comparison::{compare, validate_confidence_interval};

const BASELINE_SCHEMA_VERSION: u32 = 2;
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

#[derive(Debug, PartialEq)]
struct CaseMedian {
    id: String,
    measurement: BaselineCase,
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

fn read_current_medians(target_dir: &Path) -> Result<BTreeMap<String, BaselineCase>, String> {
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
    medians: &mut BTreeMap<String, BaselineCase>,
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

fn read_median(path: &Path) -> Result<BaselineCase, String> {
    let text = fs::read_to_string(path)
        .map_err(|error| format!("read Criterion estimates {}: {error}", path.display()))?;
    let estimates: CriterionEstimates = serde_json::from_str(&text)
        .map_err(|error| format!("parse Criterion estimates {}: {error}", path.display()))?;
    let median = BaselineCase {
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
    current: &BTreeMap<String, BaselineCase>,
) -> Result<Vec<CaseMedian>, String> {
    case_ids
        .iter()
        .map(|id| {
            let measurement = current.get(id).copied().ok_or_else(|| {
                format!("benchmark case '{id}' has no Criterion result; the benchmark did not run")
            })?;
            Ok(CaseMedian {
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
mod tests {
    use super::comparison::{
        compare_to_writer, confidence_interval_half_width_percentage, delta_percentage,
        exceeds_threshold,
    };
    use super::*;

    fn baseline_case(median_ns: f64, lower_bound_ns: f64, upper_bound_ns: f64) -> BaselineCase {
        BaselineCase {
            median_ns,
            confidence_interval: MedianConfidenceInterval {
                lower_bound_ns,
                upper_bound_ns,
            },
        }
    }

    fn write_estimates(path: &Path, median_ns: f64, lower_bound_ns: f64, upper_bound_ns: f64) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(
            path,
            format!(
                r#"{{"median":{{"point_estimate":{median_ns},"confidence_interval":{{"confidence_level":0.95,"lower_bound":{lower_bound_ns},"upper_bound":{upper_bound_ns}}}}}}}"#
            ),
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
        write_estimates(&direct, 12_345.6, 12_300.0, 12_400.0);
        write_estimates(&targeted, 98_765.4, 98_700.0, 98_800.0);

        assert_eq!(
            read_median(&direct).unwrap(),
            baseline_case(12_345.6, 12_300.0, 12_400.0)
        );
        assert_eq!(
            read_current_medians(target.path()).unwrap(),
            BTreeMap::from([
                (
                    "ecs.change-readers.0".to_string(),
                    baseline_case(12_345.6, 12_300.0, 12_400.0),
                ),
                (
                    "transform.deep-chain-8192.2d".to_string(),
                    baseline_case(98_765.4, 98_700.0, 98_800.0),
                ),
            ])
        );
    }

    #[test]
    fn delta_percentage_is_negative_for_an_improvement() {
        assert_eq!(delta_percentage(100.0, 90.0), -10.0);
        assert_eq!(delta_percentage(100.0, 140.0), 40.0);
    }

    #[test]
    fn confidence_interval_half_width_is_percentage_of_median() {
        assert_eq!(
            confidence_interval_half_width_percentage(baseline_case(100.0, 80.0, 110.0)),
            15.0
        );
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
            cases: BTreeMap::from([("unrelated.case".to_string(), baseline_case(10.0, 9.0, 11.0))]),
        };
        write_baseline(&path, &existing).unwrap();

        record(
            &path,
            &[CaseMedian {
                id: "selected.case".to_string(),
                measurement: baseline_case(20.0, 19.0, 21.0),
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
            measurement: baseline_case(20.0, 19.0, 21.0),
        }];
        let error = compare(&path, &selected, 5.0).unwrap_err();
        assert_eq!(
            error,
            "benchmark case 'ecs.change-readers.0' is absent from the baseline; record a baseline first"
        );
    }

    #[test]
    fn unstable_case_is_visible_and_not_gated() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("baseline.json");
        write_baseline(
            &path,
            &BaselineFile {
                schema_version: BASELINE_SCHEMA_VERSION,
                cases: BTreeMap::from([(
                    "unstable.case".to_string(),
                    baseline_case(100.0, 90.0, 110.0),
                )]),
            },
        )
        .unwrap();
        let selected = [CaseMedian {
            id: "unstable.case".to_string(),
            measurement: baseline_case(200.0, 190.0, 210.0),
        }];
        let mut output = Vec::new();

        compare_to_writer(&path, &selected, 5.0, &mut output).unwrap();

        assert_eq!(
            String::from_utf8(output).unwrap(),
            "CASE unstable.case baseline=100ns current=200ns delta=+100.00% ci=+/-10.00%\n\
UNSTABLE unstable.case ci=+/-10.00% exceeds threshold 5%; not gated\n\
SUMMARY gated=0 excluded_as_unstable=1\n"
        );
    }

    #[test]
    fn stable_regression_is_gated_alongside_unstable_case() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("baseline.json");
        write_baseline(
            &path,
            &BaselineFile {
                schema_version: BASELINE_SCHEMA_VERSION,
                cases: BTreeMap::from([
                    ("stable.case".to_string(), baseline_case(100.0, 95.0, 105.0)),
                    (
                        "unstable.case".to_string(),
                        baseline_case(100.0, 90.0, 110.0),
                    ),
                ]),
            },
        )
        .unwrap();
        let selected = [
            CaseMedian {
                id: "stable.case".to_string(),
                measurement: baseline_case(106.0, 105.0, 107.0),
            },
            CaseMedian {
                id: "unstable.case".to_string(),
                measurement: baseline_case(200.0, 190.0, 210.0),
            },
        ];
        let mut output = Vec::new();

        let error = compare_to_writer(&path, &selected, 5.0, &mut output).unwrap_err();

        assert_eq!(error, "1 benchmark case(s) regressed beyond 5%");
        assert_eq!(
            String::from_utf8(output).unwrap(),
            "CASE stable.case baseline=100ns current=106ns delta=+6.00% ci=+/-5.00%\n\
CASE unstable.case baseline=100ns current=200ns delta=+100.00% ci=+/-10.00%\n\
UNSTABLE unstable.case ci=+/-10.00% exceeds threshold 5%; not gated\n\
REGRESSION stable.case +6.00% exceeds 5%\n\
SUMMARY gated=1 excluded_as_unstable=1\n"
        );
    }

    #[test]
    fn schema_one_tells_user_to_rerecord() {
        let path = Path::new("baseline.json");
        let error = parse_baseline(
            path,
            r#"{"schema_version":1,"cases":{"old.case":{"median_ns":10.0}}}"#,
        )
        .unwrap_err();

        assert_eq!(
            error,
            "unsupported benchmark baseline schema 1; expected 2; remove the old baseline, then re-record it with --baseline record"
        );
    }
}
