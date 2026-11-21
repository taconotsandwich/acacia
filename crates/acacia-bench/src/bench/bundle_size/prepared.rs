use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use super::{
    ENGINE_ROOT_ENV, METRICS, build_project, engine_root, fixture, measurement, prepare_workdir,
    print_measurement, registered_cases, scaffold_project, validate_cases,
};
use crate::bench::{registry::BenchmarkTarget, storage};

#[derive(Deserialize, Serialize)]
struct PreparedBundle {
    project: PathBuf,
    app: PathBuf,
    summary: PathBuf,
}

pub(in crate::bench) fn prepare(
    root: &Path,
    target: &BenchmarkTarget,
    destination: &Path,
) -> Result<PathBuf, String> {
    validate_cases(&target.id, &target.cases)?;
    if !cfg!(target_os = "macos") {
        return Err(format!(
            "benchmark target '{}' measures a direct-Metal macOS .app and requires a macOS host",
            target.id
        ));
    }
    let engine_root = engine_root(root, std::env::var_os(ENGINE_ROOT_ENV))?;
    let workdir = prepare_workdir(root, Some(destination.as_os_str().into()))?;
    let project = workdir.path.join(fixture::PROJECT_NAME);
    scaffold_project(&engine_root, &project)?;
    fixture::configure(&engine_root, &project)?;
    build_project(&engine_root, &project)?;
    // The feature proof and cargo-bloat diagnostics can invoke build tools.
    // Complete them during preparation, before any benchmark run starts.
    let measurement = measurement::measure(&project)?;
    print_measurement(&measurement);
    let path = workdir.path.join("prepared.json");
    storage::write(
        &path,
        &PreparedBundle {
            project,
            app: measurement.app,
            summary: measurement.summary_path,
        },
    )?;
    Ok(path)
}

pub(in crate::bench) fn collect(prepared: &Path) -> Result<Vec<(String, u64)>, String> {
    let bundle: PreparedBundle = storage::read(prepared)?;
    if !bundle.project.is_dir() || !bundle.app.is_dir() {
        return Err(format!(
            "prepared bundle no longer exists: {}",
            bundle.app.display()
        ));
    }
    let summary = fs::read_to_string(&bundle.summary).map_err(|error| {
        format!(
            "read prepared bundle summary {}: {error}",
            bundle.summary.display()
        )
    })?;
    let mut lines = summary.lines();
    if lines.next() != Some("metric\tvalue") {
        return Err("prepared bundle summary must start with metric and value columns".into());
    }
    let mut values = BTreeMap::new();
    for line in lines {
        let (metric, raw) = line
            .split_once('\t')
            .ok_or_else(|| format!("invalid prepared bundle summary row: {line}"))?;
        if !METRICS.contains(&metric) {
            return Err(format!("unknown prepared bundle metric: {metric}"));
        }
        let value = raw
            .parse::<u64>()
            .map_err(|error| format!("invalid prepared bundle value for {metric}: {error}"))?;
        if values.insert(metric, value).is_some() {
            return Err(format!("duplicate prepared bundle metric: {metric}"));
        }
    }
    registered_cases()
        .into_iter()
        .zip(METRICS)
        .map(|(case, metric)| {
            values
                .get(metric)
                .copied()
                .map(|value| (case, value))
                .ok_or_else(|| format!("prepared bundle summary is missing {metric}"))
        })
        .collect()
}
