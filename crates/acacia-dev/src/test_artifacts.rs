use std::{
    collections::BTreeSet,
    fs,
    io::{BufRead as _, BufReader},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use serde_json::Value;

pub(crate) const DYNAMIC_LIBRARY_KIND: &str = "cdylib";

pub(crate) struct CargoArtifactSelector<'a> {
    pub(crate) label: &'a str,
    /// Cargo target names, which use underscores even when the package name uses dashes.
    pub(crate) target_names: &'a [&'a str],
    pub(crate) target_kind: &'a str,
    pub(crate) test_profile: bool,
}

impl CargoArtifactSelector<'_> {
    // Cargo leaves `executable` null for library artifacts, so a dynamic library
    // is only reachable through the emitted filenames.
    fn names_dynamic_libraries(&self) -> bool {
        self.target_kind == DYNAMIC_LIBRARY_KIND
    }

    fn matches(&self, message: &Value) -> bool {
        let target = message.get("target");
        target
            .and_then(|target| target.get("name"))
            .and_then(Value::as_str)
            .is_some_and(|name| self.target_names.contains(&name))
            && target
                .and_then(|target| target.get("kind"))
                .and_then(Value::as_array)
                .is_some_and(|kinds| {
                    kinds
                        .iter()
                        .any(|kind| kind.as_str() == Some(self.target_kind))
                })
            && message
                .get("profile")
                .and_then(|profile| profile.get("test"))
                .and_then(Value::as_bool)
                == Some(self.test_profile)
    }
}

pub(crate) fn capture_cargo_artifacts(
    build_label: &str,
    selector: &CargoArtifactSelector<'_>,
    command: &mut Command,
) -> Result<BTreeSet<PathBuf>, String> {
    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .map_err(|error| format!("start {build_label} build: {error}"))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| format!("{build_label} build has no stdout pipe"))?;
    let mut artifacts = BTreeSet::new();
    let mut build_finished = None;
    for line in BufReader::new(stdout).lines() {
        let line = line.map_err(|error| format!("read {build_label} build output: {error}"))?;
        match serde_json::from_str::<Value>(&line) {
            Ok(message) => {
                observe_cargo_message(&message, selector, &mut artifacts, &mut build_finished)?;
            }
            Err(_) if !line.trim().is_empty() => eprintln!("{line}"),
            Err(_) => {}
        }
    }
    let status = child
        .wait()
        .map_err(|error| format!("wait for {build_label} build: {error}"))?;
    if !status.success() {
        return Err(format!("{build_label} build failed with {status}"));
    }
    if build_finished != Some(true) {
        return Err(format!(
            "{build_label} build omitted a successful build-finished message: {build_finished:?}"
        ));
    }
    Ok(artifacts)
}

fn observe_cargo_message(
    message: &Value,
    selector: &CargoArtifactSelector<'_>,
    artifacts: &mut BTreeSet<PathBuf>,
    build_finished: &mut Option<bool>,
) -> Result<(), String> {
    match message.get("reason").and_then(Value::as_str) {
        Some("compiler-artifact")
            if selector.names_dynamic_libraries() && selector.matches(message) =>
        {
            insert_dynamic_libraries(message, selector, artifacts)?;
        }
        Some("compiler-artifact") if selector.matches(message) => {
            let executable = message
                .get("executable")
                .and_then(Value::as_str)
                .ok_or_else(|| {
                    format!(
                        "{} compiler artifact has no executable path",
                        selector.label
                    )
                })?;
            artifacts.insert(PathBuf::from(executable));
        }
        Some("compiler-message") => {
            if let Some(rendered) = message
                .get("message")
                .and_then(|value| value.get("rendered"))
                .and_then(Value::as_str)
            {
                eprint!("{rendered}");
            }
        }
        Some("build-finished") => {
            let success = message
                .get("success")
                .and_then(Value::as_bool)
                .ok_or_else(|| "Cargo build-finished message has no success value".to_owned())?;
            if build_finished.replace(success).is_some() {
                return Err("Cargo emitted more than one build-finished message".to_owned());
            }
        }
        _ => {}
    }
    Ok(())
}

fn insert_dynamic_libraries(
    message: &Value,
    selector: &CargoArtifactSelector<'_>,
    artifacts: &mut BTreeSet<PathBuf>,
) -> Result<(), String> {
    let filenames = message
        .get("filenames")
        .and_then(Value::as_array)
        .ok_or_else(|| format!("{} compiler artifact has no filenames list", selector.label))?;
    let extension = std::env::consts::DLL_EXTENSION;
    let mut named = false;
    for filename in filenames.iter().filter_map(Value::as_str) {
        let path = Path::new(filename);
        if path.extension().and_then(|found| found.to_str()) == Some(extension) {
            artifacts.insert(path.to_path_buf());
            named = true;
        }
    }
    if named {
        Ok(())
    } else {
        Err(format!(
            "{} compiler artifact names no .{extension} dynamic library",
            selector.label
        ))
    }
}

pub(crate) fn publish_executable(
    label: &str,
    source: &Path,
    destination: &Path,
) -> Result<(), String> {
    let metadata = fs::metadata(source)
        .map_err(|error| format!("inspect {label} {}: {error}", source.display()))?;
    if !metadata.is_file() || metadata.len() == 0 {
        return Err(format!(
            "{label} {} is not a nonempty regular file",
            source.display()
        ));
    }
    let parent = destination.parent().ok_or_else(|| {
        format!(
            "{label} destination {} has no parent",
            destination.display()
        )
    })?;
    fs::create_dir_all(parent)
        .map_err(|error| format!("create {label} destination {}: {error}", parent.display()))?;
    let temporary = temporary_path(parent);
    remove_generated_file(&temporary)?;
    fs::copy(source, &temporary).map_err(|error| {
        format!(
            "copy {label} {} to {}: {error}",
            source.display(),
            temporary.display()
        )
    })?;
    fs::set_permissions(&temporary, metadata.permissions()).map_err(|error| {
        format!(
            "preserve {label} permissions at {}: {error}",
            temporary.display()
        )
    })?;
    fs::File::open(&temporary)
        .and_then(|file| file.sync_all())
        .map_err(|error| format!("synchronize {label} {}: {error}", temporary.display()))?;
    remove_generated_file(destination)?;
    fs::rename(&temporary, destination)
        .map_err(|error| format!("publish {label} {}: {error}", destination.display()))?;
    let published = fs::metadata(destination).map_err(|error| {
        format!(
            "inspect published {label} {}: {error}",
            destination.display()
        )
    })?;
    if published.is_file() && published.len() == metadata.len() {
        Ok(())
    } else {
        Err(format!(
            "published {label} {} does not retain its source size",
            destination.display()
        ))
    }
}

fn temporary_path(parent: &Path) -> PathBuf {
    parent.join(format!(".acacia-test-artifact-{}.tmp", std::process::id()))
}

fn remove_generated_file(path: &Path) -> Result<(), String> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("remove generated file {}: {error}", path.display())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE_LIBTEST: CargoArtifactSelector<'static> = CargoArtifactSelector {
        label: "fixture libtest",
        target_names: &["fixture_worker"],
        target_kind: "lib",
        test_profile: true,
    };

    const FIXTURE_CDYLIB: CargoArtifactSelector<'static> = CargoArtifactSelector {
        label: "fixture cdylib",
        target_names: &["fixture_worker"],
        target_kind: DYNAMIC_LIBRARY_KIND,
        test_profile: false,
    };

    fn dynamic_library(stem: &str) -> String {
        format!("/tmp/{stem}.{}", std::env::consts::DLL_EXTENSION)
    }

    #[test]
    fn cargo_messages_select_only_the_requested_libtest_executable() {
        let mut artifacts = BTreeSet::new();
        let mut finished = None;
        for message in [
            serde_json::json!({
                "reason": "compiler-artifact",
                "target": { "name": "dependency", "kind": ["lib"] },
                "profile": { "test": true },
                "executable": "/tmp/dependency"
            }),
            serde_json::json!({
                "reason": "compiler-artifact",
                "target": { "name": "fixture_worker", "kind": ["lib"] },
                "profile": { "test": false },
                "executable": "/tmp/not-a-test"
            }),
            serde_json::json!({
                "reason": "compiler-artifact",
                "target": { "name": "fixture_worker", "kind": ["bin"] },
                "profile": { "test": true },
                "executable": "/tmp/not-the-library"
            }),
            serde_json::json!({
                "reason": "compiler-artifact",
                "target": { "name": "fixture_worker", "kind": ["lib"] },
                "profile": { "test": true },
                "executable": "/tmp/fixture-worker-test"
            }),
            serde_json::json!({ "reason": "build-finished", "success": true }),
        ] {
            observe_cargo_message(&message, &FIXTURE_LIBTEST, &mut artifacts, &mut finished)
                .unwrap();
        }
        assert_eq!(
            artifacts,
            BTreeSet::from([PathBuf::from("/tmp/fixture-worker-test")])
        );
        assert_eq!(finished, Some(true));

        let mut libraries = BTreeSet::new();
        let mut library_finished = None;
        let selected = dynamic_library("libfixture_worker");
        let message = serde_json::json!({
            "reason": "compiler-artifact",
            "target": { "name": "fixture_worker", "kind": ["rlib", DYNAMIC_LIBRARY_KIND] },
            "profile": { "test": false },
            "executable": Value::Null,
            "filenames": [
                "/tmp/libfixture_worker.rlib",
                &selected,
                "/tmp/libfixture_worker.a",
            ]
        });
        observe_cargo_message(
            &message,
            &FIXTURE_CDYLIB,
            &mut libraries,
            &mut library_finished,
        )
        .unwrap();
        assert_eq!(libraries, BTreeSet::from([PathBuf::from(selected)]));

        let unnamed = serde_json::json!({
            "reason": "compiler-artifact",
            "target": { "name": "fixture_worker", "kind": [DYNAMIC_LIBRARY_KIND] },
            "profile": { "test": false },
            "filenames": ["/tmp/libfixture_worker.rlib"]
        });
        assert!(observe_cargo_message(
            &unnamed,
            &FIXTURE_CDYLIB,
            &mut libraries,
            &mut library_finished
        )
        .is_err());

        let listless = serde_json::json!({
            "reason": "compiler-artifact",
            "target": { "name": "fixture_worker", "kind": [DYNAMIC_LIBRARY_KIND] },
            "profile": { "test": false }
        });
        assert!(observe_cargo_message(
            &listless,
            &FIXTURE_CDYLIB,
            &mut libraries,
            &mut library_finished
        )
        .is_err());
    }

    #[test]
    fn duplicate_build_finished_messages_are_rejected() {
        let mut artifacts = BTreeSet::new();
        let mut finished = None;
        let message = serde_json::json!({ "reason": "build-finished", "success": true });
        observe_cargo_message(&message, &FIXTURE_LIBTEST, &mut artifacts, &mut finished).unwrap();
        assert!(
            observe_cargo_message(&message, &FIXTURE_LIBTEST, &mut artifacts, &mut finished)
                .is_err()
        );
    }

    #[test]
    fn executable_publication_preserves_exact_bytes() {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("source");
        let destination = directory.path().join("nested/destination");
        fs::write(&source, b"fixture executable").unwrap();

        publish_executable("fixture", &source, &destination).unwrap();

        assert_eq!(fs::read(destination).unwrap(), b"fixture executable");
    }

    #[test]
    fn executable_publication_rejects_empty_sources() {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("source");
        fs::write(&source, []).unwrap();

        assert!(
            publish_executable("fixture", &source, &directory.path().join("destination")).is_err()
        );
    }
}
