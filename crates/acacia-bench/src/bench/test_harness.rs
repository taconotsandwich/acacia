use super::{fixtures, registry::BenchmarkTarget, storage::Program};
use serde_json::Value;
use std::{collections::BTreeMap, fs, path::Path, process::Command};

pub(super) fn validate_source(root: &Path, target: &BenchmarkTarget) -> Result<(), String> {
    let package = target.package.as_deref().ok_or("libtest package missing")?;
    let directory = root.join("crates").join(package);
    let manifest: toml::Value = toml::from_str(
        &fs::read_to_string(directory.join("Cargo.toml")).map_err(|error| error.to_string())?,
    )
    .map_err(|error| error.to_string())?;
    if manifest["package"]["name"].as_str() != Some(package) {
        return Err(format!(
            "{}: libtest package does not match its manifest",
            target.id
        ));
    }
    let filter = target.filter.as_deref().ok_or("libtest filter missing")?;
    if filter.is_empty()
        || !filter
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b':'))
    {
        return Err(format!("{}: invalid Rust test filter", target.id));
    }
    if let Some(test) = &target.test {
        super::registry::validate_id("test target", test)?;
    }
    for feature in &target.features {
        if manifest
            .get("features")
            .and_then(|features| features.get(feature))
            .is_none()
        {
            return Err(format!("{}: unknown package feature {feature}", target.id));
        }
    }
    let function = filter.rsplit("::").next().ok_or("empty test filter")?;
    let mut found = false;
    visit(&directory.join("src"), &mut |path| {
        if path.extension().is_some_and(|extension| extension == "rs") {
            let text = fs::read_to_string(path).map_err(|error| error.to_string())?;
            found |= text.contains(&format!("fn {function}("));
        }
        Ok(())
    })?;
    visit(&directory.join("tests"), &mut |path| {
        if path.extension().is_some_and(|extension| extension == "rs") {
            let text = fs::read_to_string(path).map_err(|error| error.to_string())?;
            found |= text.contains(&format!("fn {function}("));
        }
        Ok(())
    })?;
    if !found {
        return Err(format!(
            "{}: no source function for test filter {filter}",
            target.id
        ));
    }
    Ok(())
}

pub(super) fn prepare(
    root: &Path,
    target: &BenchmarkTarget,
    directory: &Path,
) -> Result<Program, String> {
    if let Some(capability) = super::native_fixtures::unavailable(target) {
        return Ok(Program {
            target: target.id.clone(),
            executable: Default::default(),
            arguments: vec![],
            environment: BTreeMap::from([("ACACIA_BENCH_UNAVAILABLE".into(), capability)]),
        });
    }
    let mut environment = BTreeMap::new();
    fixtures::prepare(root, target, directory, &mut environment)?;
    let mut command = Command::new("cargo");
    command
        .current_dir(root)
        .env("CARGO_INCREMENTAL", "0")
        .args([
            "test",
            "--locked",
            "--no-run",
            "--message-format=json",
            "-p",
            target.package.as_deref().ok_or("libtest package missing")?,
        ]);
    if let Some(test) = &target.test {
        command.args(["--test", test]);
    } else {
        command.arg("--lib");
    }
    if !target.features.is_empty() {
        command.args(["--features", &target.features.join(",")]);
    }
    let output = command.output().map_err(|error| error.to_string())?;
    eprint!("{}", String::from_utf8_lossy(&output.stderr));
    if !output.status.success() {
        return Err(format!(
            "{}: libtest preparation failed: {}",
            target.id, output.status
        ));
    }
    let expected = target
        .test
        .clone()
        .unwrap_or_else(|| target.package.as_deref().unwrap().replace('-', "_"));
    let executable = String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .find_map(|message| {
            (message["reason"] == "compiler-artifact"
                && message["profile"]["test"] == true
                && message["target"]["name"].as_str() == Some(expected.as_str()))
            .then(|| message["executable"].as_str().map(str::to_owned))
            .flatten()
        })
        .ok_or_else(|| format!("{}: no matching test executable", target.id))?;
    let executable = Path::new(&executable);
    let retained = directory
        .join("test-binaries")
        .join(executable.file_name().ok_or("test binary has no name")?);
    fs::create_dir_all(retained.parent().ok_or("test binary has no parent")?)
        .map_err(|error| error.to_string())?;
    if !retained.exists() {
        fs::copy(executable, &retained).map_err(|error| error.to_string())?;
    }
    let output = Command::new(&retained)
        .current_dir(root)
        .envs(&environment)
        .arg("--list")
        .output()
        .map_err(|error| error.to_string())?;
    if !output.status.success() {
        return Err(format!("{}: cannot list prepared test binary", target.id));
    }
    let filter = resolve_filter(
        &String::from_utf8_lossy(&output.stdout),
        target.filter.as_deref().unwrap(),
    )?;
    Ok(Program {
        target: target.id.clone(),
        executable: retained,
        arguments: vec![
            "--exact".into(),
            filter,
            "--include-ignored".into(),
            "--test-threads=1".into(),
            "--nocapture".into(),
        ],
        environment,
    })
}

fn resolve_filter(list: &str, filter: &str) -> Result<String, String> {
    let matches: Vec<_> = list
        .lines()
        .filter_map(|line| line.strip_suffix(": test"))
        .filter(|name| *name == filter || name.ends_with(&format!("::{filter}")))
        .collect();
    match matches.as_slice() {
        [name] => Ok((*name).to_owned()),
        _ => Err(format!(
            "test filter {filter} resolved to {} cases; require exactly one",
            matches.len()
        )),
    }
}

pub(super) fn visit(
    path: &Path,
    file: &mut impl FnMut(&Path) -> Result<(), String>,
) -> Result<(), String> {
    if !path.exists() {
        return Ok(());
    }
    if path.is_file() {
        return file(path);
    }
    let mut entries = fs::read_dir(path)
        .map_err(|error| error.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| error.to_string())?;
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        if entry.file_name() == "target" || entry.file_name() == ".git" {
            continue;
        }
        if entry
            .file_type()
            .map_err(|error| error.to_string())?
            .is_symlink()
        {
            return Err(format!(
                "libtest inputs cannot contain symlinks: {}",
                entry.path().display()
            ));
        }
        visit(&entry.path(), file)?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "../tests/bench/test_harness.rs"]
mod tests;
