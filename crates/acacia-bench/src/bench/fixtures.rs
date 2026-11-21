use super::registry::BenchmarkTarget;
use acacia_bench::registry::Fixture;
use std::{collections::BTreeMap, path::Path, process::Command};

pub(super) fn prepare(
    root: &Path,
    target: &BenchmarkTarget,
    destination: &Path,
    definitions: &BTreeMap<String, Fixture>,
    environment: &mut BTreeMap<String, super::storage::ProgramValue>,
) -> Result<(), String> {
    for name in &target.fixtures {
        let fixture = &definitions[name];
        let output = Command::new("cargo")
            .current_dir(root)
            .args(["run", "--locked", "-p", "acacia-dev-fixtures", "--"])
            .args(&fixture.build)
            .output()
            .map_err(|error| format!("{}: program cargo fixture {name}: {error}", target.id))?;
        if !output.status.success() {
            return Err(format!(
                "{}: program cargo fixture {name} failed: {}",
                target.id,
                String::from_utf8_lossy(&output.stderr)
            ));
        }
        let expand = |value: &str| value.replace("{exe}", std::env::consts::EXE_SUFFIX);
        let retained = destination.join(expand(&fixture.destination));
        std::fs::copy(root.join(expand(&fixture.output)), &retained)
            .map_err(|error| format!("{}: fixture program {name}: {error}", target.id))?;
        environment.insert(
            fixture.environment.clone(),
            super::storage::ProgramValue::path(retained),
        );
    }
    Ok(())
}
