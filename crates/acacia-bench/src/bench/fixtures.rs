use super::registry::BenchmarkTarget;
use std::{collections::BTreeMap, path::Path, process::Command};

pub(super) fn prepare(
    root: &Path,
    target: &BenchmarkTarget,
    destination: &Path,
    environment: &mut BTreeMap<String, String>,
) -> Result<(), String> {
    for fixture in &target.fixtures {
        if matches!(fixture.as_str(), "pulseaudio" | "pipewire") {
            super::native_fixtures::prepare(root, fixture, destination, environment)?;
            continue;
        }
        let (arguments, source, variable) = match fixture.as_str() {
            "wasm-bindgen" => (
                vec!["acceptance-wasm-bindgen"],
                format!(
                    "target/acacia-dev/acceptance-wasm-bindgen/bin/wasm-bindgen{}",
                    std::env::consts::EXE_SUFFIX
                ),
                "ACACIA_ACCEPTANCE_WASM_BINDGEN_PATH",
            ),
            "play-child" => (
                vec!["fixture", "play-child"],
                format!(
                    "target/acacia-dev/play-child-fixture/debug/acacia-play-child{}",
                    std::env::consts::EXE_SUFFIX
                ),
                "ACACIA_PLAY_CHILD_PATH",
            ),
            "import-worker" => (
                vec!["fixture", "import-worker"],
                format!(
                    "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker{}",
                    std::env::consts::EXE_SUFFIX
                ),
                "ACACIA_IMPORT_FIXTURE_WORKER_PATH",
            ),
            _ => return Err(format!("unknown fixture {fixture}")),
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
            _ => fixture,
        };
        let retained = destination.join(format!("{filename}{}", std::env::consts::EXE_SUFFIX));
        std::fs::copy(root.join(source), &retained).map_err(|e| e.to_string())?;
        environment.insert(variable.into(), retained.to_string_lossy().into_owned());
    }
    Ok(())
}
