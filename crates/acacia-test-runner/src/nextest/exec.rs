//! Process execution for discovering and running Cargo tests of a project's
//! declared Rust script packages through the pinned `cargo-nextest` tool.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::Instant;

use acacia_project::manifest::{ManifestError, ProjectManifest};
use acacia_project::native_plugins::resolve_native_plugins;
use acacia_test::{FailureKind, TestEvent, TestFailure, TestResult, TestStatus};

use super::protocol::{
    CargoCaseOutcome, CargoTestCase, NextestRunEvent, build_exact_filter_expression, parse_libtest_json_stream,
    parse_nextest_list_json,
};
use super::tool::{self, PinnedNextest};

/// Discover all Cargo `#[test]` cases in the project's declared Rust script
/// packages via `cargo-nextest nextest list --message-format json`.
pub(crate) fn discover_cargo_tests(
    project: &Path,
    nextest_override: Option<&Path>,
    deadline: Instant,
    canceled: &Arc<AtomicBool>,
) -> Result<Vec<CargoTestCase>, TestFailure> {
    let should_cancel = || canceled.load(Ordering::Acquire);
    acacia_process_supervisor::check_cancellation("discover Cargo script tests", Some(deadline), &should_cancel)
        .map_err(process_failure)?;

    let manifest = match ProjectManifest::load(project) {
        Ok(manifest) => manifest,
        Err(ManifestError::NotFound(_)) => return Ok(Vec::new()),
        Err(error) => return Err(TestFailure::new(FailureKind::Setup, error.to_string())),
    };
    if !manifest
        .native_plugins
        .values()
        .any(|plugin| plugin.crate_path().is_some())
    {
        return Ok(Vec::new());
    }

    let nextest =
        tool::resolve_with_control(nextest_override, Some(deadline), Some(canceled)).map_err(nextest_failure)?;
    let plugins = resolve_native_plugins(project, &manifest, Some(deadline), &should_cancel)
        .map_err(|error| TestFailure::new(FailureKind::Setup, error.to_string()))?;

    let mut seen_packages = BTreeSet::new();
    let mut all_cases = Vec::new();
    for plugin in plugins {
        let manifest_abs = plugin.declared.crate_dir.join("Cargo.toml");
        let selected_features = plugin.declared.features.selected(false, false);
        let dedup_key = (
            manifest_abs.clone(),
            plugin.declared.package_name.clone(),
            selected_features.default_features,
            selected_features.features.clone(),
        );
        if !seen_packages.insert(dedup_key) {
            continue;
        }
        let manifest_rel = project_relative_manifest(project, &manifest_abs)?;
        let mut command = nextest_subcommand(
            &nextest,
            "list",
            &manifest_abs,
            &plugin.workspace_root,
            &plugin.declared.package_name,
        );
        command.args(["--message-format", "json"]);
        selected_features.configure(&mut command);

        let description = format!("list Cargo tests for package '{}'", plugin.declared.package_name);
        let output =
            acacia_process_supervisor::run_captured(&mut command, &description, Some(deadline), &should_cancel)
                .map_err(process_failure)?;
        if !output.status.success() {
            return Err(TestFailure::new(
                FailureKind::Setup,
                format!(
                    "cargo-nextest list failed for package '{}' ({}):\n{}",
                    plugin.declared.package_name,
                    output.status,
                    String::from_utf8_lossy(&output.stderr).trim()
                ),
            ));
        }

        let cases = parse_nextest_list_json(
            &output.stdout,
            &manifest_rel,
            &manifest_abs,
            &plugin.workspace_root,
            selected_features.default_features,
            &selected_features.features,
        )?;
        all_cases.extend(cases);
    }

    let mut ids = BTreeSet::new();
    for case in &all_cases {
        if !ids.insert(case.descriptor.id.clone()) {
            return Err(TestFailure::new(
                FailureKind::Setup,
                format!("duplicate Cargo test identity: {}", case.descriptor.id),
            ));
        }
    }
    all_cases.sort_by(|left, right| left.descriptor.id.cmp(&right.descriptor.id));
    Ok(all_cases)
}

#[derive(Clone, Eq, Ord, PartialEq, PartialOrd)]
struct PackageGroupKey {
    manifest_abs: PathBuf,
    workspace_root: PathBuf,
    package_name: String,
    default_features: bool,
    features: Vec<String>,
}

/// Run the selected Cargo test cases via `cargo-nextest` with exact-id
/// filtering, one process per test, zero retries, and `libtest-json-plus`
/// structured result parsing.
pub(crate) fn run_cargo_tests(
    selected: &[&CargoTestCase],
    nextest_override: Option<&Path>,
    artifact_root: &Path,
    start_index: usize,
    deadline: Instant,
    canceled: &Arc<AtomicBool>,
    event: &mut impl FnMut(TestEvent),
) -> Result<Vec<TestResult>, TestFailure> {
    if selected.is_empty() {
        return Ok(Vec::new());
    }
    let nextest =
        tool::resolve_with_control(nextest_override, Some(deadline), Some(canceled)).map_err(nextest_failure)?;

    let mut groups: BTreeMap<PackageGroupKey, Vec<(usize, &CargoTestCase)>> = BTreeMap::new();
    for (offset, case) in selected.iter().enumerate() {
        let key = PackageGroupKey {
            manifest_abs: case.manifest_abs.clone(),
            workspace_root: case.workspace_root.clone(),
            package_name: case.package_name.clone(),
            default_features: case.default_features,
            features: case.features.clone(),
        };
        groups.entry(key).or_default().push((start_index + offset, *case));
    }

    let mut ordered_results: Vec<(usize, TestResult)> = Vec::with_capacity(selected.len());
    for (group, group_cases) in groups {
        if canceled.load(Ordering::Acquire) {
            for (index, case) in group_cases {
                let result = canceled_result(case);
                event(TestEvent::Started {
                    id: case.descriptor.id.clone(),
                });
                event(TestEvent::Finished { result: result.clone() });
                ordered_results.push((index, result));
            }
            continue;
        }
        let group_results =
            run_package_group(&nextest, &group, &group_cases, artifact_root, deadline, canceled, event)?;
        ordered_results.extend(group_results);
    }

    ordered_results.sort_by_key(|(index, _)| *index);
    Ok(ordered_results.into_iter().map(|(_, result)| result).collect())
}

fn run_package_group(
    nextest: &PinnedNextest,
    group: &PackageGroupKey,
    group_cases: &[(usize, &CargoTestCase)],
    artifact_root: &Path,
    deadline: Instant,
    canceled: &Arc<AtomicBool>,
    event: &mut impl FnMut(TestEvent),
) -> Result<Vec<(usize, TestResult)>, TestFailure> {
    let should_cancel = || canceled.load(Ordering::Acquire);
    let pairs: Vec<(&str, &str)> = group_cases
        .iter()
        .map(|(_, case)| (case.binary_id.as_str(), case.case_name.as_str()))
        .collect();
    let filter_expr = build_exact_filter_expression(&pairs);

    let mut command = nextest_subcommand(
        nextest,
        "run",
        &group.manifest_abs,
        &group.workspace_root,
        &group.package_name,
    );
    command.args([
        "--retries",
        "0",
        "--no-fail-fast",
        "--message-format",
        "libtest-json-plus",
        "-E",
        &filter_expr,
    ]);
    command.env("NEXTEST_EXPERIMENTAL_LIBTEST_JSON", "1");
    if !group.default_features {
        command.arg("--no-default-features");
    }
    if !group.features.is_empty() {
        command.arg("--features").arg(group.features.join(","));
    }

    let description = format!("run Cargo tests for package '{}'", group.package_name);
    let output =
        match acacia_process_supervisor::run_captured(&mut command, &description, Some(deadline), &should_cancel) {
            Ok(output) => output,
            Err(error)
                if error.kind == acacia_process_supervisor::ProcessRunErrorKind::Canceled && error.cleanup_complete =>
            {
                let mut results = Vec::with_capacity(group_cases.len());
                for &(index, case) in group_cases {
                    let result = canceled_result(case);
                    event(TestEvent::Started {
                        id: case.descriptor.id.clone(),
                    });
                    event(TestEvent::Finished { result: result.clone() });
                    results.push((index, result));
                }
                return Ok(results);
            }
            Err(error) => return Err(process_failure(error)),
        };

    let stream_events = parse_libtest_json_stream(&output.stdout)?;
    if stream_events.is_empty() && !output.status.success() {
        return Err(TestFailure::new(
            FailureKind::Setup,
            format!(
                "cargo-nextest run failed for package '{}' ({}):\n{}",
                group.package_name,
                output.status,
                String::from_utf8_lossy(&output.stderr).trim()
            ),
        ));
    }

    let lookup: BTreeMap<String, (usize, &CargoTestCase)> = group_cases
        .iter()
        .map(|&(index, case)| (case.libtest_name(), (index, case)))
        .collect();
    let mut started_ids = BTreeSet::new();
    let mut finished_map: BTreeMap<usize, TestResult> = BTreeMap::new();

    for stream_event in stream_events {
        match stream_event {
            NextestRunEvent::TestStarted { name } => {
                if let Some(&(_, case)) = lookup.get(&name)
                    && started_ids.insert(case.descriptor.id.clone())
                {
                    event(TestEvent::Started {
                        id: case.descriptor.id.clone(),
                    });
                }
            }
            NextestRunEvent::TestFinished {
                name,
                outcome,
                elapsed_ms,
                stdout,
            } => {
                let Some(&(index, case)) = lookup.get(&name) else {
                    continue;
                };
                if started_ids.insert(case.descriptor.id.clone()) {
                    event(TestEvent::Started {
                        id: case.descriptor.id.clone(),
                    });
                }
                let result = build_case_result(case, outcome, elapsed_ms, stdout.as_deref(), artifact_root, index);
                event(TestEvent::Finished { result: result.clone() });
                finished_map.insert(index, result);
            }
        }
    }

    let mut results = Vec::with_capacity(group_cases.len());
    for &(index, case) in group_cases {
        let result = match finished_map.remove(&index) {
            Some(result) => result,
            None => {
                if started_ids.insert(case.descriptor.id.clone()) {
                    event(TestEvent::Started {
                        id: case.descriptor.id.clone(),
                    });
                }
                let result = if canceled.load(Ordering::Acquire) {
                    canceled_result(case)
                } else {
                    missing_result(case, &output.status)
                };
                event(TestEvent::Finished { result: result.clone() });
                result
            }
        };
        results.push((index, result));
    }

    Ok(results)
}

pub(super) fn nextest_subcommand(
    nextest: &PinnedNextest,
    subcommand: &str,
    manifest_abs: &Path,
    workspace_root: &Path,
    package_name: &str,
) -> Command {
    let mut command = Command::new(nextest.executable());
    command
        .args(["nextest", subcommand])
        .arg("--manifest-path")
        .arg(manifest_abs)
        .arg("-p")
        .arg(package_name)
        .args(["--color", "never", "--no-pager", "--user-config-file", "none"])
        .current_dir(workspace_root)
        .env("CARGO_TERM_COLOR", "never");
    acacia_engine_identity::toolchain::link_system_libraries(&mut command);
    acacia_engine_identity::toolchain::use_shipped_nasm(&mut command);
    acacia_paths::pipeline_cache::share_directory(&mut command);
    command
}

fn build_case_result(
    case: &CargoTestCase,
    outcome: CargoCaseOutcome,
    elapsed_ms: u64,
    stdout: Option<&str>,
    artifact_root: &Path,
    index: usize,
) -> TestResult {
    let mut artifacts = Vec::new();
    if let Some(text) = stdout.filter(|text| !text.trim().is_empty()) {
        let case_dir = artifact_root.join(index.to_string());
        if std::fs::create_dir_all(&case_dir).is_ok() && std::fs::write(case_dir.join("output.txt"), text).is_ok() {
            artifacts.push("output.txt".to_string());
        }
    }

    let (status, failures) = match outcome {
        CargoCaseOutcome::Passed => (TestStatus::Passed, Vec::new()),
        CargoCaseOutcome::Failed => {
            let message = stdout
                .map(str::trim)
                .filter(|text| !text.is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| format!("Cargo test {} failed", case.descriptor.id));
            let mut failure = TestFailure::new(FailureKind::Assertion, message);
            failure.source = Some(case.descriptor.source.clone());
            (TestStatus::Failed, vec![failure])
        }
        CargoCaseOutcome::TimedOut => {
            let message = stdout
                .map(str::trim)
                .filter(|text| !text.is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| format!("Cargo test {} timed out", case.descriptor.id));
            let mut failure = TestFailure::new(FailureKind::Timeout, message);
            failure.source = Some(case.descriptor.source.clone());
            (TestStatus::Failed, vec![failure])
        }
        CargoCaseOutcome::Ignored => {
            let mut failure = TestFailure::new(
                FailureKind::Setup,
                format!("Cargo test {} was skipped as ignored", case.descriptor.id),
            );
            failure.source = Some(case.descriptor.source.clone());
            (TestStatus::Failed, vec![failure])
        }
    };

    TestResult {
        descriptor: case.descriptor.clone(),
        status,
        frames: 0,
        fixed_ticks: 0,
        elapsed_ms,
        failures,
        observations: Vec::new(),
        measurements: Vec::new(),
        artifacts,
        logs: Vec::new(),
    }
}

fn canceled_result(case: &CargoTestCase) -> TestResult {
    TestResult {
        descriptor: case.descriptor.clone(),
        status: TestStatus::Canceled,
        frames: 0,
        fixed_ticks: 0,
        elapsed_ms: 0,
        failures: vec![TestFailure::new(FailureKind::Canceled, "test run canceled")],
        observations: Vec::new(),
        measurements: Vec::new(),
        artifacts: Vec::new(),
        logs: Vec::new(),
    }
}

fn missing_result(case: &CargoTestCase, status: &std::process::ExitStatus) -> TestResult {
    TestResult {
        descriptor: case.descriptor.clone(),
        status: TestStatus::Failed,
        frames: 0,
        fixed_ticks: 0,
        elapsed_ms: 0,
        failures: vec![TestFailure::new(
            FailureKind::Infrastructure,
            format!(
                "cargo-nextest exited ({status}) without reporting a result for {}",
                case.descriptor.id
            ),
        )],
        observations: Vec::new(),
        measurements: Vec::new(),
        artifacts: Vec::new(),
        logs: Vec::new(),
    }
}

fn project_relative_manifest(project: &Path, manifest_abs: &Path) -> Result<String, TestFailure> {
    let canonical_project = project.canonicalize().unwrap_or_else(|_| project.to_path_buf());
    let canonical_manifest = manifest_abs
        .canonicalize()
        .unwrap_or_else(|_| manifest_abs.to_path_buf());
    let relative = canonical_manifest.strip_prefix(&canonical_project).map_err(|_| {
        TestFailure::new(
            FailureKind::Setup,
            format!(
                "Cargo manifest {} is outside project root {}",
                canonical_manifest.display(),
                canonical_project.display()
            ),
        )
    })?;
    Ok(relative.to_string_lossy().replace('\\', "/"))
}

fn nextest_failure(error: tool::NextestToolError) -> TestFailure {
    match error {
        tool::NextestToolError::Interrupted(error) => process_failure(error),
        _ => TestFailure::new(FailureKind::Setup, error.to_string()),
    }
}

fn process_failure(error: acacia_process_supervisor::ProcessRunError) -> TestFailure {
    use acacia_process_supervisor::ProcessRunErrorKind;
    let kind = match error.kind {
        ProcessRunErrorKind::Canceled if error.cleanup_complete => FailureKind::Canceled,
        ProcessRunErrorKind::Deadline if error.cleanup_complete => FailureKind::Timeout,
        ProcessRunErrorKind::Spawn if error.cleanup_complete => FailureKind::Setup,
        _ => FailureKind::Infrastructure,
    };
    TestFailure::new(kind, error.to_string())
}
