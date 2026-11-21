use super::{
    metrics::{Metric, Sample},
    registry::BenchmarkTarget,
    storage::Program,
};
use serde_json::Value;
use std::{collections::BTreeMap, fs, path::Path, process::Command};

#[derive(Default)]
pub(super) struct Batch {
    pub samples: Vec<Sample>,
    pub context: BTreeMap<String, String>,
}

pub(super) fn collect(
    root: &Path,
    target: &BenchmarkTarget,
    program: &Program,
    case: Option<&str>,
    raw: &Path,
) -> Result<Batch, String> {
    fs::create_dir_all(raw).map_err(|e| e.to_string())?;
    if !program.executable.is_file() {
        return Err(format!(
            "prepared binary is missing: {}",
            program.executable.display()
        ));
    }
    if target.runner == "ci-backends" {
        return super::ci::collect(root, &program.executable, case, raw);
    }
    let mut batch = Batch::default();
    if target.runner == "bundle-size" {
        for (id, value) in super::bundle_size::collect(&program.executable)? {
            row(
                &mut batch,
                id.clone(),
                if id.ends_with("variants") {
                    Metric::Count
                } else {
                    Metric::Bytes
                },
                value as f64,
            )?;
        }
        return Ok(batch);
    }
    let counted = matches!(
        target.runner.as_str(),
        "cargo-instructions" | "cargo-callgrind" | "dotnet-callgrind"
    );
    let native = super::native_fixtures::command(program, &mut batch.context)?;
    let wrapped = native.is_some();
    let mut command = if let Some(command) = native {
        command
    } else if counted {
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
    if !wrapped {
        command.args(&program.arguments);
    }
    command.envs(&program.environment).current_dir(root);
    let result_file = raw.join("measurements.jsonl");
    command
        .env("ACACIA_BENCH_OUTPUT", &result_file)
        .env("ACACIA_BENCH_RUN", "1");
    if counted {
        command.env("ACACIA_BENCH_CALLGRIND", "1");
        if target.runner == "dotnet-callgrind" {
            command.args(["--case", case.ok_or("managed case missing")?]);
        } else {
            command.arg("--test");
            if target.runner != "cargo-callgrind" {
                command.arg(format!(
                    "{}$",
                    case.ok_or("CPU case missing")?.replace('.', "\\.")
                ));
            }
        }
    } else if target.runner == "dotnet-example" {
        if let Some(case) = case {
            command.args(["--case", case]);
        }
    } else if target.runner == "cargo-criterion" {
        command.arg("--test");
        if let Some(case) = case {
            command.arg(format!("{}$", case.replace('.', "\\.")));
        }
    }
    let output = command
        .output()
        .map_err(|e| format!("start {}: {e}", target.id))?;
    fs::write(raw.join("stdout.txt"), &output.stdout).map_err(|e| e.to_string())?;
    fs::write(raw.join("stderr.txt"), &output.stderr).map_err(|e| e.to_string())?;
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
        row(
            &mut batch,
            case.ok_or("instruction case missing")?.into(),
            Metric::Instructions,
            instructions as f64,
        )?;
        if result_file.is_file() {
            measurements(
                &fs::read(&result_file).map_err(|e| e.to_string())?,
                &mut batch,
            )?;
        }
    } else if target.runner == "cargo-counter" {
        counters(target, &output.stdout, &mut batch)?;
    } else {
        let data = fs::read(&result_file)
            .map_err(|e| format!("{} emitted no measurement records: {e}", target.id))?;
        measurements(&data, &mut batch)?;
    }
    reduce_time_observations(target, &mut batch);
    Ok(batch)
}

fn instruction_total(directory: &Path) -> Result<u64, String> {
    let mut total = 0_u64;
    for entry in fs::read_dir(directory).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        if !entry
            .file_name()
            .to_string_lossy()
            .starts_with("callgrind.")
        {
            continue;
        }
        let content = fs::read_to_string(entry.path()).map_err(|e| e.to_string())?;
        let events = content
            .lines()
            .find_map(|line| line.strip_prefix("events:"))
            .ok_or("Callgrind events missing")?;
        let index = events
            .split_whitespace()
            .position(|event| event == "Ir")
            .ok_or("Callgrind Ir event missing")?;
        let summary = content
            .lines()
            .find_map(|line| line.strip_prefix("totals:"))
            .ok_or("Callgrind totals missing")?;
        let value = summary
            .split_whitespace()
            .nth(index)
            .ok_or("Callgrind Ir total missing")?
            .parse::<u64>()
            .map_err(|e| e.to_string())?;
        total = total
            .checked_add(value)
            .ok_or("instruction total overflow")?;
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
        row(
            batch,
            id.into(),
            metric,
            value["value"].as_f64().ok_or("metric value missing")?,
        )?;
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
        for (field, metric) in [
            ("allocations", Metric::Count),
            ("allocated_bytes", Metric::Bytes),
            ("deallocations", Metric::Count),
            ("freed_bytes", Metric::Bytes),
            ("pool_inline_bytes", Metric::Bytes),
        ] {
            if let Some(value) = value[field].as_u64() {
                row(
                    batch,
                    format!("{prefix}.{case}.{size}.{field}"),
                    metric,
                    value as f64,
                )?;
            }
        }
    }
    if batch.samples.is_empty() {
        Err("counter workload emitted no values".into())
    } else {
        Ok(())
    }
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
        });
    }
    Ok(())
}

#[cfg(test)]
#[path = "../tests/bench/execute.rs"]
mod tests;

fn reduce_time_observations(target: &BenchmarkTarget, batch: &mut Batch) {
    for sample in &mut batch.samples {
        if matches!(sample.metric, Metric::Nanoseconds | Metric::GpuNanoseconds) {
            let bound = target
                .bounds
                .iter()
                .find(|bound| bound.case == sample.id && bound.metric == sample.metric);
            let minimum = bound
                .and_then(|bound| bound.minimum)
                .or_else(|| target.minimums.get(&sample.id).copied());
            let maximum = bound
                .and_then(|bound| bound.maximum)
                .or_else(|| target.limits.get(&sample.id).copied());
            let crosses = |limit: f64, less: bool| {
                let violations = sample
                    .values
                    .iter()
                    .filter(|value| {
                        if less {
                            **value < limit
                        } else {
                            **value > limit
                        }
                    })
                    .count();
                violations > 0 && violations < sample.values.len()
            };
            if minimum.is_some_and(|limit| crosses(limit, true))
                || maximum.is_some_and(|limit| crosses(limit, false))
            {
                sample.inconclusive =
                    Some("observations within a repeat cross an absolute time limit".into());
            }
        }
        match sample.metric {
            Metric::GpuNanoseconds => {
                sample.values.sort_by(f64::total_cmp);
                sample.values = vec![sample.values[sample.values.len() / 2]];
            }
            Metric::Nanoseconds => {
                sample.values = vec![sample.values.iter().copied().fold(0.0, f64::max)];
            }
            _ => {}
        }
    }
}
