use super::registry::BenchmarkTarget;
use std::{collections::BTreeMap, path::Path, process::Command};

pub(super) fn prepare(
    root: &Path,
    target: &BenchmarkTarget,
    destination: &Path,
    environment: &mut BTreeMap<String, String>,
) -> Result<(), String> {
    for fixture in &target.fixtures {
        let (arguments, source, variable) = match fixture {
            super::schema::Fixture::WasmBindgen => (
                vec!["acceptance-wasm-bindgen"],
                format!(
                    "target/acacia-dev/acceptance-wasm-bindgen/bin/wasm-bindgen{}",
                    std::env::consts::EXE_SUFFIX
                ),
                "ACACIA_ACCEPTANCE_WASM_BINDGEN_PATH",
            ),
            super::schema::Fixture::PlayChild => (
                vec!["fixture", "play-child"],
                format!(
                    "target/acacia-dev/play-child-fixture/debug/acacia-play-child{}",
                    std::env::consts::EXE_SUFFIX
                ),
                "ACACIA_PLAY_CHILD_PATH",
            ),
            super::schema::Fixture::ImportWorker => (
                vec!["fixture", "import-worker"],
                format!(
                    "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker{}",
                    std::env::consts::EXE_SUFFIX
                ),
                "ACACIA_IMPORT_FIXTURE_WORKER_PATH",
            ),
        };
        let status = Command::new("cargo")
            .current_dir(root)
            .args(["run", "--locked", "-p", "acacia-dev-fixtures", "--"])
            .args(arguments)
            .status()
            .map_err(|e| e.to_string())?;
        if !status.success() {
            return Err(format!("fixture {fixture} preparation failed: {status}"));
        }
        let filename = match fixture.as_str() {
            "import-worker" => "acacia-import-worker",
            "play-child" => "acacia-play-child",
            _ => fixture.as_str(),
        };
        let retained = destination.join(format!("{filename}{}", std::env::consts::EXE_SUFFIX));
        std::fs::copy(root.join(source), &retained).map_err(|e| e.to_string())?;
        environment.insert(variable.into(), retained.to_string_lossy().into_owned());
    }
    Ok(())
}
