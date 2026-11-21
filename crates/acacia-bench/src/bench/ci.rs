use super::{
    execute::Batch,
    metrics::{Metric, Sample},
};
#[path = "ci/accounting.rs"]
mod accounting;

use acacia_bench::registry::CiCase;
use acacia_file_lock::{FileLock, TryLockError};
use accounting::{measurement_reason, quiet_reason};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    env,
    fs::{self, OpenOptions},
    path::{Path, PathBuf},
    process::Command,
};

pub(super) fn prepare(root: &Path, destination: &Path) -> Result<PathBuf, String> {
    fs::create_dir_all(destination).map_err(|e| e.to_string())?;
    let marker = destination.join("ci.json");
    let Some(source) = env::var_os("ACACIA_BENCH_CI_SOURCE") else {
        fs::write(&marker, serde_json::to_vec(&serde_json::json!({
            "schema":1,"unavailable":"ci-workers",
            "reason":"set ACACIA_BENCH_CI_SOURCE to an immutable CI source run before bench build"
        })).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;
        return Ok(marker);
    };
    let output = Command::new("just")
        .current_dir(root)
        .args(["--justfile"])
        .arg(root.join(".config/just/ci/mod.just"))
        .arg("_benchmark-prepare")
        .arg(source)
        .arg(destination)
        .output()
        .map_err(|e| e.to_string())?;
    fs::write(destination.join("prepare.stdout.txt"), &output.stdout).map_err(|e| e.to_string())?;
    fs::write(destination.join("prepare.stderr.txt"), &output.stderr).map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(format!(
            "CI preparation failed: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    let metadata = read(&marker)?;
    accounting::allocation(&metadata)?;
    Ok(marker)
}

pub(super) fn collect(
    _root: &Path,
    prepared: &Path,
    cases: &BTreeMap<String, CiCase>,
    case: Option<&str>,
    raw: &Path,
) -> Result<Batch, String> {
    let selected = match case {
        Some(case) if cases.contains_key(case) => vec![case],
        Some(case) => return Err(format!("unknown CI benchmark case {case}")),
        None => cases.keys().map(String::as_str).collect(),
    };
    fs::create_dir_all(raw).map_err(|e| e.to_string())?;
    let metadata = read(prepared)?;
    if let Some(reason) = metadata["reason"]
        .as_str()
        .filter(|_| metadata["unavailable"] == "ci-workers")
    {
        return Ok(inconclusive(&selected, reason));
    }
    if metadata["schema"].as_u64() != Some(1) {
        return Err("unsupported CI benchmark preparation".into());
    }
    let Some(reason) = env::var("ACACIA_BENCH_CI_RESERVATION")
        .ok()
        .filter(|reason| !reason.trim().is_empty())
    else {
        return Ok(inconclusive(
            &selected,
            "set ACACIA_BENCH_CI_RESERVATION to the reason the actual CI worker hosts are reserved",
        ));
    };
    let state = PathBuf::from(
        metadata["ci_state"]
            .as_str()
            .ok_or("prepared CI state missing")?,
    );
    let lock_file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(state.join(".benchmark.lock"))
        .map_err(|e| e.to_string())?;
    let lock = match FileLock::try_lock(lock_file) {
        Ok(lock) => lock,
        Err(TryLockError::WouldBlock(_)) => {
            return Ok(inconclusive(
                &selected,
                "another CI benchmark holds the worker reservation",
            ));
        }
        Err(TryLockError::Error(error)) => return Err(error.to_string()),
    };
    let token = super::storage::identity();
    let reservation = Reservation {
        state,
        token: token.clone(),
        _lock: lock,
    };
    let reserved = invoke(
        prepared,
        "_benchmark-reserve",
        &[&token, &reason],
        raw,
        "reservation",
    )?;
    if reserved["available"].as_bool() != Some(true) {
        return Ok(inconclusive(
            &selected,
            reserved["reason"]
                .as_str()
                .unwrap_or("CI workers are already in use"),
        ));
    }
    let mut batch = Batch::default();
    for id in selected {
        let workload = &cases[id];
        let backend = workload.backend.as_str();
        let case_raw = raw.join(id.replace('.', "-"));
        fs::create_dir_all(&case_raw).map_err(|error| error.to_string())?;
        let before = invoke(
            prepared,
            "_benchmark-telemetry",
            &[backend],
            &case_raw,
            &format!("{backend}-before"),
        );
        let (before, initial_reason) = match before {
            Ok(before) => {
                let reason =
                    quiet_reason(&before, metadata["spec"]["cpus"].as_f64().unwrap_or(0.0));
                (before, reason)
            }
            Err(error) => (
                Value::Null,
                Some(format!("worker telemetry unavailable: {error}")),
            ),
        };
        let measured = invoke(
            prepared,
            "_benchmark-execute",
            &[id, &token, backend, &workload.cache],
            &case_raw,
            &id.replace('.', "-"),
        )?;
        let after = invoke(
            prepared,
            "_benchmark-telemetry",
            &[backend],
            &case_raw,
            &format!("{backend}-after"),
        );
        let owned = invoke(
            prepared,
            "_benchmark-verify-reservation",
            &[&token],
            &case_raw,
            "reservation-after",
        );
        let boot = before["boot_id"].as_str().map(str::to_owned).or_else(|| {
            after
                .as_ref()
                .ok()
                .and_then(|after| after["boot_id"].as_str())
                .map(str::to_owned)
        });
        let reservation_reason = match owned {
            Ok(owned) if owned["available"].as_bool() == Some(true) => None,
            Ok(_) => Some("CI worker reservation changed during measurement".into()),
            Err(error) => Some(format!(
                "CI worker reservation evidence unavailable: {error}"
            )),
        };
        let mut inconclusive_reason = initial_reason.or(reservation_reason);
        match after {
            Ok(after) => {
                if let Some(reason) = measurement_reason(&before, &after, &measured, &metadata, id)
                {
                    inconclusive_reason.get_or_insert(reason);
                }
            }
            Err(error) => {
                inconclusive_reason.get_or_insert_with(|| {
                    format!("CI worker post-run telemetry unavailable: {error}")
                });
            }
        }
        if boot.is_none() {
            inconclusive_reason.get_or_insert_with(|| "CI worker boot identity unavailable".into());
        }
        let Some(value) = measured["elapsed_nanoseconds"]
            .as_f64()
            .filter(|value| value.is_finite() && *value > 0.0)
        else {
            batch.samples.extend(
                inconclusive(&[id], "CI backend emitted no valid elapsed measurement").samples,
            );
            continue;
        };
        batch.samples.push(Sample {
            id: id.into(),
            metric: Metric::Nanoseconds,
            values: vec![value],
            absolute_limit: None,
            minimum_limit: None,
            inconclusive: inconclusive_reason,
        });
        if let Some(boot) = boot {
            batch.context.insert(format!("{backend}.boot-id"), boot);
        }
    }
    for field in [
        "input_sha256",
        "resource_ratio",
        "spec",
        "worker_config",
        "worker_nodes",
    ] {
        batch.context.insert(
            format!("ci.{field}"),
            serde_json::to_string(&metadata[field]).map_err(|e| e.to_string())?,
        );
    }
    drop(reservation);
    Ok(batch)
}

fn inconclusive(cases: &[&str], reason: &str) -> Batch {
    Batch {
        samples: cases
            .iter()
            .map(|case| Sample {
                id: (*case).into(),
                metric: Metric::Nanoseconds,
                values: Vec::new(),
                absolute_limit: None,
                minimum_limit: None,
                inconclusive: Some(format!("UNAVAILABLE ci-workers: {reason}")),
            })
            .collect(),
        context: BTreeMap::new(),
    }
}

fn read(path: &Path) -> Result<Value, String> {
    serde_json::from_slice(&fs::read(path).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}

fn invoke(
    prepared: &Path,
    recipe: &str,
    arguments: &[&str],
    raw: &Path,
    label: &str,
) -> Result<Value, String> {
    let directory = prepared.parent().ok_or("CI marker has no parent")?;
    let metadata = read(prepared)?;
    let state = metadata["ci_state"].as_str().ok_or("CI state missing")?;
    let output = Command::new("just")
        .args(["--justfile"])
        .arg(directory.join("controller/.config/just/ci/mod.just"))
        .arg(recipe)
        .arg(directory)
        .args(arguments)
        .env("ACACIA_CI_STATE", state)
        .env("ACACIA_BENCH_CI_RAW", raw)
        .output()
        .map_err(|error| format!("program just {recipe}: {error}"))?;
    fs::write(raw.join(format!("{label}.stdout.json")), &output.stdout)
        .map_err(|e| e.to_string())?;
    fs::write(raw.join(format!("{label}.stderr.txt")), &output.stderr)
        .map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(format!(
            "{recipe}: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    serde_json::from_slice(&output.stdout).map_err(|error| {
        format!(
            "program just {recipe}: invalid worker JSON: {error}; stdout={:?}; stderr={:?}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )
    })
}

struct Reservation {
    state: PathBuf,
    token: String,
    _lock: FileLock,
}
impl Drop for Reservation {
    fn drop(&mut self) {
        let path = self.state.join("benchmark-reservation.json");
        if read(&path)
            .ok()
            .is_some_and(|value| value["token"].as_str() == Some(self.token.as_str()))
        {
            let _ = fs::remove_file(path);
        }
    }
}

#[cfg(test)]
#[path = "../tests/bench/ci.rs"]
mod tests;
