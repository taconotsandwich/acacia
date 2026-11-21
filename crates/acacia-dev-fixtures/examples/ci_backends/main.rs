mod accounting;

use acacia_file_lock::{FileLock, TryLockError};
use accounting::{measurement_reason, quiet_reason};
use serde::Deserialize;
use serde_json::Value;
use std::{
    collections::BTreeMap,
    env,
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CiCase {
    backend: String,
    cache: String,
}

struct Sample {
    id: String,
    metric: &'static str,
    values: Vec<f64>,
    inconclusive: Option<String>,
    failed: Option<String>,
}

#[derive(Default)]
struct Batch {
    samples: Vec<Sample>,
    context: BTreeMap<String, String>,
}

fn main() {
    if let Err(error) = execute(&env::args().skip(1).collect::<Vec<_>>()) {
        eprintln!("CI benchmark workload: {error}");
        std::process::exit(1);
    }
}

fn execute(arguments: &[String]) -> Result<(), String> {
    match arguments {
        [operation, root, destination, cases] if operation == "prepare" => {
            parse_cases(cases)?;
            prepare(Path::new(root), Path::new(destination))?;
            Ok(())
        }
        [operation, destination, cases] if operation == "run" => {
            let cases = parse_cases(cases)?;
            let output = PathBuf::from(
                env::var_os("ACACIA_BENCH_OUTPUT").ok_or("ACACIA_BENCH_OUTPUT is unset")?,
            );
            let raw = output
                .parent()
                .ok_or_else(|| format!("measurement output has no parent: {}", output.display()))?
                .join("ci-workers");
            let case = env::var("ACACIA_BENCH_CASE").ok();
            let batch = collect(
                &Path::new(destination).join("ci.json"),
                &cases,
                case.as_deref(),
                &raw,
            )?;
            emit(&output, &batch)
        }
        _ => Err("expected prepare ROOT DEST CASES_JSON or run DEST CASES_JSON".into()),
    }
}

fn parse_cases(text: &str) -> Result<BTreeMap<String, CiCase>, String> {
    let cases: BTreeMap<String, CiCase> = serde_json::from_str(text)
        .map_err(|error| format!("invalid CI workload cases: {error}"))?;
    if cases.is_empty()
        || cases.iter().any(|(id, case)| {
            id.trim().is_empty() || case.backend.trim().is_empty() || case.cache.trim().is_empty()
        })
    {
        return Err("CI workload cases require nonempty ids, backends and cache modes".into());
    }
    Ok(cases)
}

fn emit(path: &Path, batch: &Batch) -> Result<(), String> {
    let mut output = OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|error| format!("open CI measurement output {}: {error}", path.display()))?;
    let mut record = |value: Value| -> Result<(), String> {
        serde_json::to_writer(&mut output, &value)
            .map_err(|error| format!("write CI measurement output {}: {error}", path.display()))?;
        output
            .write_all(b"\n")
            .map_err(|error| format!("write CI measurement output {}: {error}", path.display()))
    };
    for sample in &batch.samples {
        if sample.values.is_empty() {
            record(serde_json::json!({
                "case":sample.id,"metric":sample.metric,"value":null,
                "inconclusive":sample.inconclusive,"failed":sample.failed
            }))?;
        }
        for value in &sample.values {
            record(serde_json::json!({
                "case":sample.id,"metric":sample.metric,"value":value,
                "inconclusive":sample.inconclusive,"failed":sample.failed
            }))?;
        }
    }
    for (key, value) in &batch.context {
        record(serde_json::json!({"context":key,"value":value}))?;
    }
    Ok(())
}

fn prepare(root: &Path, destination: &Path) -> Result<PathBuf, String> {
    fs::create_dir_all(destination)
        .map_err(|error| format!("create CI preparation {}: {error}", destination.display()))?;
    let marker = destination.join("ci.json");
    let source = env::var_os("ACACIA_BENCH_CI_SOURCE")
        .ok_or("ACACIA_BENCH_CI_SOURCE is unset for CI fixture preparation")?;
    let output = Command::new("just")
        .current_dir(root)
        .args(["--justfile"])
        .arg(root.join(".config/just/ci/mod.just"))
        .arg("_benchmark-prepare")
        .arg(source)
        .arg(destination)
        .output()
        .map_err(|error| format!("program just CI prepare in {}: {error}", root.display()))?;
    write(destination.join("prepare.stdout.txt"), &output.stdout)?;
    write(destination.join("prepare.stderr.txt"), &output.stderr)?;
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

fn collect(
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
    fs::create_dir_all(raw)
        .map_err(|error| format!("create CI raw output {}: {error}", raw.display()))?;
    let metadata = read(prepared)?;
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
            .ok_or_else(|| format!("prepared CI state missing in {}", prepared.display()))?,
    );
    let lock_path = state.join(".benchmark.lock");
    let lock_file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(&lock_path)
        .map_err(|error| format!("open CI worker lock {}: {error}", lock_path.display()))?;
    let lock = match FileLock::try_lock(lock_file) {
        Ok(lock) => lock,
        Err(TryLockError::WouldBlock(_)) => {
            return Ok(inconclusive(
                &selected,
                "another CI benchmark holds the worker reservation",
            ));
        }
        Err(TryLockError::Error(error)) => {
            return Err(format!(
                "reserve CI workers {}: {error}",
                lock_path.display()
            ));
        }
    };
    let token = identity()?;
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
        fs::create_dir_all(&case_raw).map_err(|error| {
            format!("create CI case {id} output {}: {error}", case_raw.display())
        })?;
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
        let measured = match invoke(
            prepared,
            "_benchmark-execute",
            &[id, &token, backend, &workload.cache],
            &case_raw,
            &id.replace('.', "-"),
        ) {
            Ok(measured) => measured,
            Err(error) => {
                batch.samples.push(Sample {
                    id: id.into(),
                    metric: "nanoseconds",
                    values: Vec::new(),
                    inconclusive: None,
                    failed: Some(error),
                });
                continue;
            }
        };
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
                if let Some(reason) =
                    measurement_reason(&before, &after, &measured, &metadata, &workload.cache)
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
            metric: "nanoseconds",
            values: vec![value],
            inconclusive: inconclusive_reason,
            failed: None,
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
                metric: "nanoseconds",
                values: Vec::new(),
                inconclusive: Some(format!("UNAVAILABLE ci-workers: {reason}")),
                failed: None,
            })
            .collect(),
        context: BTreeMap::new(),
    }
}

fn read(path: &Path) -> Result<Value, String> {
    serde_json::from_slice(
        &fs::read(path).map_err(|error| format!("read CI input {}: {error}", path.display()))?,
    )
    .map_err(|error| format!("parse CI input {}: {error}", path.display()))
}

fn write(path: PathBuf, bytes: &[u8]) -> Result<(), String> {
    fs::write(&path, bytes).map_err(|error| format!("write CI output {}: {error}", path.display()))
}

fn identity() -> Result<String, String> {
    Ok(format!(
        "{}-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|error| format!("CI reservation clock: {error}"))?
            .as_nanos(),
        std::process::id()
    ))
}

fn invoke(
    prepared: &Path,
    recipe: &str,
    arguments: &[&str],
    raw: &Path,
    label: &str,
) -> Result<Value, String> {
    let directory = prepared
        .parent()
        .ok_or_else(|| format!("CI marker has no parent: {}", prepared.display()))?;
    let metadata = read(prepared)?;
    let state = metadata["ci_state"]
        .as_str()
        .ok_or_else(|| format!("CI state missing in {}", prepared.display()))?;
    let output = Command::new("just")
        .args(["--justfile"])
        .arg(directory.join("controller/.config/just/ci/mod.just"))
        .arg(recipe)
        .arg(directory)
        .args(arguments)
        .env("ACACIA_CI_STATE", state)
        .env("ACACIA_BENCH_CI_RAW", raw)
        .output()
        .map_err(|error| format!("program just {recipe} in {}: {error}", directory.display()))?;
    write(raw.join(format!("{label}.stdout.json")), &output.stdout)?;
    write(raw.join(format!("{label}.stderr.txt")), &output.stderr)?;
    if !output.status.success() {
        return Err(format!(
            "program just {recipe} in {} failed with {}: {}",
            directory.display(),
            output.status,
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
#[path = "../../src/tests/ci.rs"]
mod tests;
