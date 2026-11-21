use super::{
    metrics::{Metric, Sample},
    registry::BenchmarkTarget,
    storage::Program,
};
use acacia_bench::registry::Runner;
use serde_json::Value;
use std::{collections::BTreeMap, fs, path::Path, process::Command};

#[derive(Default)]
pub(super) struct Batch {
    pub samples: Vec<Sample>,
    pub context: BTreeMap<String, String>,
}

pub(super) fn collect(
    _root: &Path,
    target: &BenchmarkTarget,
    program: &Program,
    case: Option<&str>,
    raw: &Path,
) -> Result<Batch, String> {
    collect_inner(_root, target, program, case, raw).map_err(|error| {
        format!(
            "{}: program {}: {error}",
            target.id,
            program.executable.display()
        )
    })
}

fn collect_inner(
    _root: &Path,
    target: &BenchmarkTarget,
    program: &Program,
    case: Option<&str>,
    raw: &Path,
) -> Result<Batch, String> {
    fs::create_dir_all(raw).map_err(|e| format!("create raw directory {}: {e}", raw.display()))?;
    if !program.executable.is_file() {
        return Err(format!(
            "{}: prepared program is missing: {}",
            target.id,
            program.executable.display()
        ));
    }
    let mut batch = Batch::default();
    let counted = target.instructions();
    let mut command = if counted {
        let mut command = Command::new("valgrind");
        command
            .args([
                "--tool=callgrind",
                "--instr-atstart=no",
                "--error-exitcode=3",
            ])
            .arg(format!(
                "--callgrind-out-file={}/callgrind.%p",
                raw.display()
            ))
            .arg(&program.executable);
        command
    } else {
        Command::new(&program.executable)
    };
    program.configure(&mut command)?;
    let result_file = raw.join("measurements.jsonl");
    command
        .env("ACACIA_BENCH_OUTPUT", &result_file)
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
        return Err(format!(
            "{} failed: {}\n{}\n{}",
            target.id,
            output.status,
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    if counted {
        let instructions = instruction_total(raw)?;
        if instructions == 0 {
            return Err(format!("{}: no measured instructions", target.id));
        }
        let case = case.ok_or("instruction case missing")?;
        row(
            &mut batch,
            case.into(),
            target
                .case_metrics
                .get(case)
                .cloned()
                .unwrap_or_else(|| target.metric.clone()),
            instructions as f64,
        )?;
        if result_file.is_file() {
            measurements(
                &fs::read(&result_file)
                    .map_err(|e| format!("read {}: {e}", result_file.display()))?,
                &mut batch,
            )?;
        }
    } else if target.runner == Runner::CargoCounter {
        counters(target, &output.stdout, &mut batch)?;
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
    for sample in &mut batch.samples {
        sample.metric = sample.metric.resolve(&target.metrics)?;
        if let Some(error) = &mut sample.failed {
            *error = format!(
                "{}: program {}: {error}",
                target.id,
                program.executable.display()
            );
        }
    }
    reduce_time_observations(target, &mut batch);
    Ok(batch)
}

fn instruction_total(directory: &Path) -> Result<u64, String> {
    let mut total = 0_u64;
    for entry in fs::read_dir(directory)
        .map_err(|e| format!("read Callgrind directory {}: {e}", directory.display()))?
    {
        let entry =
            entry.map_err(|e| format!("read Callgrind entry in {}: {e}", directory.display()))?;
        if !entry
            .file_name()
            .to_string_lossy()
            .starts_with("callgrind.")
        {
            continue;
        }
        let path = entry.path();
        let content = fs::read_to_string(&path)
            .map_err(|e| format!("read Callgrind input {}: {e}", path.display()))?;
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
            let text = value["value"]
                .as_str()
                .ok_or("context value must be a string")?;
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
        let metric: Metric =
            serde_json::from_value(value["metric"].clone()).map_err(|e| e.to_string())?;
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

fn counters(target: &BenchmarkTarget, output: &[u8], batch: &mut Batch) -> Result<(), String> {
    let prefix = target.cases.first().ok_or("counter case missing")?;
    for line in String::from_utf8_lossy(output).lines() {
        let Ok(value) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let case = value["case"].as_str().ok_or("counter operation missing")?;
        let size = value["size"].as_u64().ok_or("counter size missing")?;
        for (field, unit) in [
            ("allocations", "count"),
            ("allocated_bytes", "bytes"),
            ("deallocations", "count"),
            ("freed_bytes", "bytes"),
            ("pool_inline_bytes", "bytes"),
        ] {
            if let Some(value) = value[field].as_u64() {
                let id = format!("{prefix}.{case}.{size}.{field}");
                let metric = counter_metric(target, &id, unit)?;
                row(batch, id, metric, value as f64)?;
            }
        }
    }
    if batch.samples.is_empty() {
        Err("counter workload emitted no values".into())
    } else {
        Ok(())
    }
}

fn counter_metric(target: &BenchmarkTarget, case: &str, unit: &str) -> Result<Metric, String> {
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
                    (case == id.as_str() || case.starts_with(&format!("{id}.")))
                        && metric.unit() == Some(unit)
                })
                .max_by_key(|(id, _)| id.len())
                .map(|(_, metric)| metric),
        )
        .chain(std::iter::once(&target.metric))
        .find(|metric| metric.unit() == Some(unit));
    if let Some(metric) = declared {
        return Ok(metric.clone());
    }
    if let Some((metric, _)) = target
        .metrics
        .iter()
        .find(|(metric, definition)| metric.as_str() == unit && definition.unit == unit)
    {
        return metric.resolve(&target.metrics);
    }
    let candidates: Vec<_> = target
        .metrics
        .iter()
        .filter(|(_, definition)| definition.unit == unit)
        .collect();
    if let [(metric, _)] = candidates.as_slice() {
        return metric.resolve(&target.metrics);
    }
    Err(format!(
        "{}: counter {case} needs one declared metric for unit {unit}; found {}",
        target.id,
        candidates.len()
    ))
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
                    bound.minimum.is_some_and(|min| *value < min)
                        || bound.maximum.is_some_and(|max| *value > max)
                })
            });
            let mean = sample.values.iter().sum::<f64>() / sample.values.len() as f64;
            sample.values = vec![violation.unwrap_or(mean)];
        }
    }
}
