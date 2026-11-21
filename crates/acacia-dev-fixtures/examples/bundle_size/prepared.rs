use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

use acacia_benchmark_support::{record_measurement, set_case};
use serde::{Deserialize, Serialize};

use super::{
    ENGINE_ROOT_ENV, build_project, engine_root, fixture, measurement, prepare_workdir,
    print_measurement, scaffold_project,
};

#[derive(Deserialize, Serialize)]
struct PreparedBundle {
    project: PathBuf,
    app: PathBuf,
    summary: PathBuf,
}

pub(super) fn prepare(root: &Path, destination: &Path) -> Result<(), String> {
    if std::env::var_os("ACACIA_BENCH_RUN").is_some() {
        return Err("bundle fixture preparation is forbidden during measurement".into());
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
    let bundle = PreparedBundle {
        project: relative(destination, &project)?,
        app: relative(destination, &measurement.app)?,
        summary: relative(destination, &measurement.summary_path)?,
    };
    let bytes = serde_json::to_vec(&bundle)
        .map_err(|error| format!("serialize prepared bundle {}: {error}", path.display()))?;
    fs::write(&path, bytes)
        .map_err(|error| format!("write prepared bundle {}: {error}", path.display()))?;
    Ok(())
}

pub(super) fn collect(destination: &Path) -> Result<(), String> {
    let prepared = destination.join("prepared.json");
    let bytes = fs::read(&prepared)
        .map_err(|error| format!("read prepared bundle {}: {error}", prepared.display()))?;
    let bundle: PreparedBundle = serde_json::from_slice(&bytes)
        .map_err(|error| format!("parse prepared bundle {}: {error}", prepared.display()))?;
    let project = destination.join(bundle.project);
    let app = destination.join(bundle.app);
    let summary_path = destination.join(bundle.summary);
    if !project.is_dir() || !app.is_dir() {
        return Err(format!(
            "prepared bundle no longer exists: {}",
            app.display()
        ));
    }
    let summary = fs::read_to_string(&summary_path).map_err(|error| {
        format!(
            "read prepared bundle summary {}: {error}",
            summary_path.display()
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
        let value = raw
            .parse::<u64>()
            .map_err(|error| format!("invalid prepared bundle value for {metric}: {error}"))?;
        if values.insert(metric, value).is_some() {
            return Err(format!("duplicate prepared bundle metric: {metric}"));
        }
    }
    for (name, metric) in [
        ("total-bytes", "bytes"),
        ("exe-bytes", "bytes"),
        ("shader-library-bytes", "bytes"),
        ("shader-variants", "count"),
    ] {
        let value = values.get(name).copied().ok_or_else(|| {
            format!(
                "prepared bundle summary {} is missing {name}",
                summary_path.display()
            )
        })?;
        set_case(&format!(
            "build.bundle-size.{}.{name}",
            fixture::PROJECT_NAME
        ));
        record_measurement(metric, value as f64);
    }
    Ok(())
}

fn relative(destination: &Path, path: &Path) -> Result<PathBuf, String> {
    path.strip_prefix(destination)
        .map(Path::to_path_buf)
        .map_err(|error| {
            format!(
                "retain bundle path {} under {}: {error}",
                path.display(),
                destination.display()
            )
        })
}
