use super::{
    metrics::{Metric, Sample},
    registry::BenchmarkTarget,
    storage::Program,
};
use acacia_bench::registry::Runner;
use serde_json::Value;
use std::{
    collections::BTreeMap,
    fs,
    path::Path,
    process::{Command, Output},
};

/// The address space the .NET garbage collector reserves under Valgrind:
/// 32 GiB, in the hexadecimal form the runtime reads.
///
/// By default the collector reserves twice the machine's memory, which
/// Valgrind cannot always hand out; the runtime then fails to start. A fixed
/// range starts on every machine and is the same reservation on each.
const MANAGED_HEAP_RANGE: &str = "0x800000000";

#[derive(Default)]
pub(super) struct Batch {
    pub samples: Vec<Sample>,
    pub context: BTreeMap<String, String>,
}

pub(super) fn collect(
    target: &BenchmarkTarget,
    program: &Program,
    case: Option<&str>,
    raw: &Path,
) -> Result<Batch, String> {
    collect_inner(target, program, case, raw)
        .map_err(|error| format!("{}: program {}: {error}", target.id, program.executable.display()))
}

/// Runs `case` of `target` to its end outside Valgrind and reads nothing it
/// measured: a counted program takes the same arguments as under Callgrind,
/// whose client requests do nothing there.
pub(super) fn start(target: &BenchmarkTarget, program: &Program, case: Option<&str>, raw: &Path) -> Result<(), String> {
    launch(target, program, case, raw, false)
        .and_then(|output| {
            let criterion = matches!(target.runner, Runner::CargoInstructions | Runner::CargoCriterion);
            if criterion && !criterion_ran(&output.stdout) {
                return Err(format!("Criterion has no case {}", case.unwrap_or(&target.id)));
            }
            Ok(())
        })
        .map_err(|error| format!("{}: program {}: {error}", target.id, program.executable.display()))
}

/// Whether Criterion in test mode ran a case: a filter that matches none runs
/// nothing and still exits with success. The filter names one case whole, and
/// the line Criterion prints for it cuts long names, so the line is enough.
fn criterion_ran(stdout: &[u8]) -> bool {
    String::from_utf8_lossy(stdout)
        .lines()
        .any(|line| line.starts_with("Testing "))
}

fn collect_inner(target: &BenchmarkTarget, program: &Program, case: Option<&str>, raw: &Path) -> Result<Batch, String> {
    let output = launch(target, program, case, raw, true)?;
    let mut batch = Batch::default();
    let counted = target.instructions();
    let result_file = raw.join(RESULT_FILE);
    if counted {
        let instructions = instruction_total(raw)?;
        if instructions == 0 {
            return Err(format!("{}: no measured instructions", target.id));
        }
        let case = case.ok_or("instruction case missing")?;
        let metric = target
            .case_metrics
            .get(case)
            .cloned()
            .unwrap_or_else(|| target.metric.clone());
        row(&mut batch, case.into(), metric, instructions as f64)?;
        if result_file.is_file() {
            measurements(
                &fs::read(&result_file).map_err(|e| format!("read {}: {e}", result_file.display()))?,
                &mut batch,
            )?;
        }
    } else if target.runner == Runner::CargoCounter {
        counters(target, &output.stdout, &mut batch)?;
    } else if target.runner == Runner::ProjectTest {
        let report_bytes = read_project_test_report(&output.stdout)?;
        project_test_measurements(target, &report_bytes, &mut batch)?;
    } else {
        let data = fs::read(&result_file).map_err(|e| {
            format!(
                "{} emitted no measurement records at {}: {e}",
                target.id,
                result_file.display()
            )
        })?;
        measurements(&data, &mut batch)?;
    }
    normalize(target, &mut batch)?;
    for sample in &mut batch.samples {
        if let Some(error) = &mut sample.failed {
            *error = format!("{}: program {}: {error}", target.id, program.executable.display());
        }
    }
    reduce_time_observations(target, &mut batch);
    Ok(batch)
}

/// The file under a raw directory a workload appends its measurements to.
const RESULT_FILE: &str = "measurements.jsonl";

/// Runs the program of `target` for `case` and keeps what it printed under
/// `raw`. A counted program runs under Callgrind only when `valgrind` is set.
fn launch(
    target: &BenchmarkTarget,
    program: &Program,
    case: Option<&str>,
    raw: &Path,
    valgrind: bool,
) -> Result<Output, String> {
    fs::create_dir_all(raw).map_err(|e| format!("create raw directory {}: {e}", raw.display()))?;
    if !program.executable.is_file() {
        return Err(format!(
            "{}: prepared program is missing: {}",
            target.id,
            program.executable.display()
        ));
    }
    let counted = target.instructions();
    let mut command = if counted && valgrind {
        callgrind(target, raw, &program.executable)
    } else {
        Command::new(&program.executable)
    };
    program.configure(&mut command)?;
    command
        .env("ACACIA_BENCH_OUTPUT", raw.join(RESULT_FILE))
        .env("ACACIA_BENCH_RUN", "1");
    if counted {
        command.env("ACACIA_BENCH_CALLGRIND", "1");
        if target.runner == Runner::DotnetCallgrind {
            command.args(["--case", case.ok_or("managed case missing")?]);
        } else if target.runner == Runner::Command {
            command.env("ACACIA_BENCH_CASE", case.ok_or("command case missing")?);
        } else {
            command.arg("--test");
            if target.runner != Runner::CargoCallgrind {
                command.arg(format!(
                    "^(.*/)?{}$",
                    case.ok_or("CPU case missing")?.replace('.', "\\.")
                ));
            }
        }
    } else if target.runner == Runner::DotnetExample {
        if let Some(case) = case {
            command.args(["--case", case]);
        }
    } else if target.runner == Runner::CargoCriterion {
        command.arg("--test");
        if let Some(case) = case {
            command.arg(format!("^(.*/)?{}$", case.replace('.', "\\.")));
        }
    }
    let output = command.output().map_err(|e| {
        format!(
            "{}: program {}: {e}",
            target.id,
            command.get_program().to_string_lossy()
        )
    })?;
    fs::write(raw.join("stdout.txt"), &output.stdout)
        .map_err(|e| format!("write {}/stdout.txt: {e}", raw.display()))?;
    fs::write(raw.join("stderr.txt"), &output.stderr)
        .map_err(|e| format!("write {}/stderr.txt: {e}", raw.display()))?;
    if !output.status.success() {
        if target.runner == Runner::ProjectTest
            && let Ok(report_bytes) = read_project_test_report(&output.stdout)
            && let Err(diagnostic) = project_test_measurements(target, &report_bytes, &mut Batch::default())
        {
            return Err(diagnostic);
        }
        return Err(format!(
            "{} failed: {}\n{}\n{}",
            target.id,
            output.status,
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(output)
}

fn callgrind(target: &BenchmarkTarget, raw: &Path, executable: &Path) -> Command {
    let mut command = Command::new("valgrind");
    // Fedora sets DEBUGINFOD_URLS, which makes valgrind query a debuginfod
    // server for every object it loads. A benchmark never reaches the network.
    command.env_remove("DEBUGINFOD_URLS");
    command.args(["--tool=callgrind", "--instr-atstart=no", "--error-exitcode=3"]);
    // Valgrind runs one thread at a time. Left to the host, the order in which
    // they get their turn, and with it how long an idle worker polls, depends
    // on what else the host runs; taking turns, it does not.
    command.arg("--fair-sched=yes");
    if target.runner == Runner::DotnetCallgrind || target.tools.contains_key("dotnet") {
        // With W^X the .NET runtime patches code through a second, file-backed
        // mapping. Valgrind only checks file-backed code for self-modification
        // with --smc-check=all; without it a run can execute stale code.
        command.arg("--smc-check=all");
        command.env("DOTNET_GCRegionRange", MANAGED_HEAP_RANGE);
    }
    command
        .arg(format!("--callgrind-out-file={}/callgrind.%p", raw.display()))
        .arg(executable);
    command
}

fn normalize(target: &BenchmarkTarget, batch: &mut Batch) -> Result<(), String> {
    for sample in &mut batch.samples {
        sample.metric = sample
            .metric
            .resolve(&target.metrics)
            .map_err(|error| error.to_string())?;
        for value in &mut sample.values {
            *value /= sample.metric.scale();
        }
    }
    Ok(())
}

fn instruction_total(directory: &Path) -> Result<u64, String> {
    let mut total = 0_u64;
    for entry in
        fs::read_dir(directory).map_err(|e| format!("read Callgrind directory {}: {e}", directory.display()))?
    {
        let entry = entry.map_err(|e| format!("read Callgrind entry in {}: {e}", directory.display()))?;
        if !entry.file_name().to_string_lossy().starts_with("callgrind.") {
            continue;
        }
        let path = entry.path();
        let content = fs::read_to_string(&path).map_err(|e| format!("read Callgrind input {}: {e}", path.display()))?;
        let events = content
            .lines()
            .find_map(|line| line.strip_prefix("events:"))
            .ok_or_else(|| format!("Callgrind events missing in {}", path.display()))?;
        let index = events
            .split_whitespace()
            .position(|event| event == "Ir")
            .ok_or_else(|| format!("Callgrind Ir event missing in {}", path.display()))?;
        let summary = content
            .lines()
            .find_map(|line| line.strip_prefix("totals:"))
            .ok_or_else(|| format!("Callgrind totals missing in {}", path.display()))?;
        let value = summary
            .split_whitespace()
            .nth(index)
            .ok_or_else(|| format!("Callgrind Ir total missing in {}", path.display()))?
            .parse::<u64>()
            .map_err(|error| format!("parse Callgrind Ir total in {}: {error}", path.display()))?;
        total = total
            .checked_add(value)
            .ok_or_else(|| format!("instruction total overflow reading {}", path.display()))?;
    }
    Ok(total)
}

fn measurements(output: &[u8], batch: &mut Batch) -> Result<(), String> {
    for line in String::from_utf8_lossy(output).lines() {
        let value: Value = serde_json::from_str(line).map_err(|e| e.to_string())?;
        if let Some(context) = value["context"].as_str() {
            let text = value["value"].as_str().ok_or("context value must be a string")?;
            if batch
                .context
                .insert(context.into(), text.into())
                .is_some_and(|old| old != text)
            {
                return Err("device context changed within measurement batch".into());
            }
            continue;
        }
        let id = value["case"].as_str().ok_or("measurement case missing")?;
        let metric: Metric = serde_json::from_value(value["metric"].clone()).map_err(|e| e.to_string())?;
        let reason = value["inconclusive"].as_str();
        let failed = value["failed"].as_str();
        if let Some(number) = value["value"].as_f64() {
            row(batch, id.into(), metric.clone(), number)?;
        } else if reason.is_some() || failed.is_some() {
            batch.samples.push(Sample {
                id: id.into(),
                metric: metric.clone(),
                values: Vec::new(),
                absolute_limit: None,
                minimum_limit: None,
                inconclusive: reason.map(str::to_owned),
                failed: failed.map(str::to_owned),
            });
        } else {
            return Err(format!(
                "measurement {id} ({metric}) has no numeric value or absence reason"
            ));
        }
        for sample in batch
            .samples
            .iter_mut()
            .filter(|sample| sample.id == id && sample.metric == metric)
        {
            if let Some(reason) = reason {
                sample.inconclusive = Some(reason.into());
            }
            if let Some(failed) = failed {
                sample.failed = Some(failed.into());
            }
        }
    }
    Ok(())
}

fn read_project_test_report(stdout: &[u8]) -> Result<Vec<u8>, String> {
    let report: Value =
        serde_json::from_slice(stdout).map_err(|error| format!("parse project-test report JSON: {error}"))?;
    if let Some(artifact_root) = report["artifact_root"].as_str() {
        let results_path = Path::new(artifact_root).join("results.json");
        if results_path.is_file() {
            return fs::read(&results_path).map_err(|error| format!("read {}: {error}", results_path.display()));
        }
    }
    Ok(stdout.to_vec())
}

fn project_test_measurements(target: &BenchmarkTarget, data: &[u8], batch: &mut Batch) -> Result<(), String> {
    let report: Value =
        serde_json::from_slice(data).map_err(|error| format!("parse project-test results.json: {error}"))?;
    let results = report["results"]
        .as_array()
        .ok_or("project-test results.json missing results array")?;
    let metrics = ProjectTestMetrics {
        time: find_project_test_metric(target, "nanoseconds", |def| def.time()),
        count: find_project_test_metric(target, "count", |def| def.unit == "count"),
        bytes: find_project_test_metric(target, "bytes", |def| def.unit == "bytes"),
    };

    let mut emitted = 0usize;
    let mut seen = EmittedCases::default();
    for result in results {
        let test_id = result["descriptor"]["id"].as_str().unwrap_or("<unknown>");
        check_project_test_result_status(test_id, result)?;
        let Some(measurements) = result["measurements"].as_array() else {
            continue;
        };
        let test_prefix = normalize_project_test_id(test_id);
        for (index, item) in measurements.iter().enumerate() {
            emitted += emit_project_test_measurement(test_id, &test_prefix, index, item, &metrics, &mut seen, batch)?;
        }
    }
    if emitted == 0 {
        return Err(format!(
            "{}: project-test results.json contained no measurements",
            target.id
        ));
    }
    Ok(())
}

struct ProjectTestMetrics {
    time: Option<Metric>,
    count: Option<Metric>,
    bytes: Option<Metric>,
}

fn check_project_test_result_status(test_id: &str, result: &Value) -> Result<(), String> {
    let status = result["status"].as_str().unwrap_or("unknown");
    let failures = result["failures"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    if status == "passed" && failures.is_empty() {
        return Ok(());
    }
    let messages = failures
        .iter()
        .filter_map(|failure| failure["message"].as_str())
        .collect::<Vec<_>>()
        .join("; ");
    let detail = if messages.is_empty() {
        format!("status {status}")
    } else {
        messages
    };
    Err(format!("project test '{test_id}' failed: {detail}"))
}

fn normalize_project_test_id(test_id: &str) -> String {
    let mut normalized = String::with_capacity(test_id.len());
    let mut last_dot = false;
    for ch in test_id.replace("::", ".").chars() {
        let lower = ch.to_ascii_lowercase();
        let mapped = if lower.is_ascii_lowercase() || lower.is_ascii_digit() || matches!(lower, '.' | '_' | '-') {
            lower
        } else {
            '-'
        };
        if mapped == '.' {
            if !last_dot && !normalized.is_empty() {
                normalized.push('.');
                last_dot = true;
            }
        } else {
            normalized.push(mapped);
            last_dot = false;
        }
    }
    normalized.trim_end_matches('.').to_owned()
}

#[derive(Default)]
struct EmittedCases {
    prefixes: BTreeMap<String, String>,
    metrics: BTreeMap<(String, Metric), String>,
}

fn emit_project_test_measurement(
    test_id: &str,
    test_prefix: &str,
    measurement_index: usize,
    item: &Value,
    metrics: &ProjectTestMetrics,
    seen: &mut EmittedCases,
    batch: &mut Batch,
) -> Result<usize, String> {
    let name = item["name"]
        .as_str()
        .filter(|value| !value.is_empty())
        .ok_or("project-test measurement missing name")?;
    let case_prefix = if test_prefix.is_empty() {
        name.to_owned()
    } else {
        format!("{test_prefix}.{name}")
    };
    let source = format!("test '{test_id}' measurement '{name}' (#{})", measurement_index + 1);
    if let Some(previous) = seen.prefixes.insert(case_prefix.clone(), source.clone()) {
        return Err(format!(
            "duplicate benchmark case id '{case_prefix}' emitted by both {previous} and {source}"
        ));
    }
    let mut push_unique = |id: String, metric: Metric, value: f64| -> Result<(), String> {
        if let Some(previous) = seen.metrics.insert((id.clone(), metric.clone()), source.clone()) {
            return Err(format!(
                "duplicate benchmark case id '{id}' ({metric}) emitted by both {previous} and {source}"
            ));
        }
        row(batch, id, metric, value)
    };
    let mut emitted = 0usize;
    if let Some(metric) = &metrics.time {
        let factor = if metric.unit() == Some("ms") { 1.0 } else { 1_000_000.0 };
        let median_ms = item["median_frame_ms"]
            .as_f64()
            .ok_or_else(|| format!("measurement '{name}' missing median_frame_ms"))?;
        let p95_ms = item["p95_frame_ms"]
            .as_f64()
            .ok_or_else(|| format!("measurement '{name}' missing p95_frame_ms"))?;
        push_unique(
            format!("{case_prefix}.frame_ms_median"),
            metric.clone(),
            median_ms * factor,
        )?;
        push_unique(format!("{case_prefix}.frame_ms_p95"), metric.clone(), p95_ms * factor)?;
        emitted += 2;
    }
    if let Some(metric) = &metrics.count
        && let Some(allocs) = item["allocations_per_frame"].as_u64()
    {
        push_unique(
            format!("{case_prefix}.allocations_per_frame"),
            metric.clone(),
            allocs as f64,
        )?;
        emitted += 1;
    }
    if let Some(metric) = &metrics.bytes {
        for field in [
            "allocated_bytes_per_frame",
            "peak_rss_growth_bytes",
            "managed_allocated_bytes_per_frame",
        ] {
            if let Some(value) = item[field].as_u64() {
                push_unique(format!("{case_prefix}.{field}"), metric.clone(), value as f64)?;
                emitted += 1;
            }
        }
    }
    Ok(emitted)
}

fn find_project_test_metric(
    target: &BenchmarkTarget,
    preferred: &str,
    predicate: impl Fn(&acacia_bench::registry::MetricDefinition) -> bool,
) -> Option<Metric> {
    if let Some((metric, definition)) = target.metrics.get_key_value(&Metric::from(preferred))
        && predicate(definition)
    {
        return metric.resolve(&target.metrics).ok();
    }
    target
        .metrics
        .iter()
        .find(|(_, definition)| predicate(definition))
        .and_then(|(metric, _)| metric.resolve(&target.metrics).ok())
}

fn counters(target: &BenchmarkTarget, output: &[u8], batch: &mut Batch) -> Result<(), String> {
    let prefix = target.cases.first().ok_or("counter case missing")?;
    for line in String::from_utf8_lossy(output).lines() {
        let Ok(value) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let case = value["case"].as_str().ok_or("counter operation missing")?;
        let size = value["size"].as_u64().ok_or("counter size missing")?;
        for (metric, definition) in &target.metrics {
            for field in &definition.counter_fields {
                if let Some(value) = value[field.as_str()].as_u64() {
                    let id = format!("{prefix}.{case}.{size}.{field}");
                    let metric = counter_metric(target, &id, &definition.unit, metric)?;
                    row(batch, id, metric, value as f64)?;
                }
            }
        }
    }
    if batch.samples.is_empty() {
        Err("counter workload emitted no values".into())
    } else {
        Ok(())
    }
}

fn counter_metric(target: &BenchmarkTarget, case: &str, unit: &str, fallback: &Metric) -> Result<Metric, String> {
    let declared = target
        .bounds
        .iter()
        .filter(|bound| bound.case == case)
        .map(|bound| &bound.metric)
        .chain(
            target
                .required_outputs
                .iter()
                .filter(|output| output.case == case)
                .map(|output| &output.metric),
        )
        .chain(
            target
                .case_metrics
                .iter()
                .filter(|(id, metric)| {
                    (case == id.as_str() || case.starts_with(&format!("{id}."))) && metric.unit() == Some(unit)
                })
                .max_by_key(|(id, _)| id.len())
                .map(|(_, metric)| metric),
        )
        .chain(std::iter::once(&target.metric))
        .find(|metric| metric.unit() == Some(unit));
    if let Some(metric) = declared {
        return Ok(metric.clone());
    }
    fallback.resolve(&target.metrics).map_err(|error| error.to_string())
}

fn row(batch: &mut Batch, id: String, metric: Metric, value: f64) -> Result<(), String> {
    if !value.is_finite() || value < 0.0 {
        return Err(format!("{id}: invalid metric value"));
    }
    if let Some(sample) = batch
        .samples
        .iter_mut()
        .find(|sample| sample.id == id && sample.metric == metric)
    {
        sample.values.push(value);
    } else {
        batch.samples.push(Sample {
            id,
            metric,
            values: vec![value],
            absolute_limit: None,
            minimum_limit: None,
            inconclusive: None,
            failed: None,
        });
    }
    Ok(())
}

#[cfg(test)]
#[path = "../tests/bench/execute.rs"]
mod tests;

fn reduce_time_observations(target: &BenchmarkTarget, batch: &mut Batch) {
    for sample in &mut batch.samples {
        if sample.metric.time() && !sample.values.is_empty() {
            let bound = target
                .bounds
                .iter()
                .find(|bound| bound.case == sample.id && bound.metric == sample.metric);
            let violation = sample.values.iter().copied().find(|value| {
                bound.is_some_and(|bound| {
                    bound.minimum.is_some_and(|min| *value < min) || bound.maximum.is_some_and(|max| *value > max)
                })
            });
            let mean = sample.values.iter().sum::<f64>() / sample.values.len() as f64;
            sample.values = vec![violation.unwrap_or(mean)];
        }
    }
}
