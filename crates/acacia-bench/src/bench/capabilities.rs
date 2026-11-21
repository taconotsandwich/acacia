use super::registry::BenchmarkSelection;
use std::{collections::BTreeMap, path::Path, process::Command};

pub(super) fn preflight(
    root: &Path,
    selection: &BenchmarkSelection,
) -> Result<BTreeMap<String, bool>, String> {
    let mut availability = BTreeMap::new();
    for capability in selection
        .targets
        .iter()
        .flat_map(|target| &target.capabilities)
    {
        if availability.contains_key(capability) {
            continue;
        }
        let probe = match capability.as_str() {
            "gpu" => "gpu-adapter",
            "audio-output-device" | "chrome-for-testing" | "linux-network-isolation" => capability,
            _ => continue,
        };
        let output = Command::new("cargo")
            .current_dir(root)
            .args([
                "run",
                "--locked",
                "--quiet",
                "-p",
                "acacia-dev-probe",
                "--",
                probe,
            ])
            .output()
            .map_err(|error| format!("capability preflight {capability}: {error}"))?;
        match output.status.code() {
            Some(0) => {
                availability.insert(capability.clone(), true);
            }
            Some(77) => {
                println!(
                    "UNAVAILABLE {capability}: {}",
                    String::from_utf8_lossy(&output.stderr)
                );
                availability.insert(capability.clone(), false);
            }
            _ => {
                return Err(format!(
                    "capability preflight {capability} failed: {}",
                    String::from_utf8_lossy(&output.stderr)
                ));
            }
        }
    }
    Ok(availability)
}
