use std::path::Path;

use super::{captured_output, AcceptanceCatalog};

pub(super) fn qualify_acceptance_catalog(
    catalog: &AcceptanceCatalog,
    repository_root: &Path,
    stdout: Option<&str>,
    stderr: Option<&str>,
) -> Result<String, String> {
    let qualification = crate::acceptance_catalog::qualify_paths(repository_root, &catalog.paths)?;
    let marker = qualification.marker();
    let output = captured_output(stdout, stderr)?;
    require_exact_catalog_marker(&output, &marker)?;
    let counts = qualification.counts();
    Ok(format!(
        "complete acceptance catalog selected={} passed={} failed={} unavailable={} skipped={} disputed={} run_failures={} targets={}",
        counts.selected(),
        counts.passed(),
        counts.failed(),
        counts.unavailable(),
        counts.skipped(),
        counts.disputed(),
        counts.run_failures(),
        qualification.executions().len(),
    ))
}

fn require_exact_catalog_marker(output: &str, marker: &str) -> Result<(), String> {
    let matching = output
        .lines()
        .filter(|line| line.starts_with(acacia_acceptance::COMPLETE_ACCEPTANCE_CATALOG_MARKER))
        .collect::<Vec<_>>();
    match matching.as_slice() {
        [actual] if *actual == marker => {}
        [] => {
            return Err(format!(
                "complete acceptance catalog process omitted exact marker {marker:?}"
            ))
        }
        [actual] => {
            return Err(format!(
                "complete acceptance catalog process emitted marker {actual:?}; expected {marker:?}"
            ))
        }
        _ => {
            return Err(format!(
                "complete acceptance catalog process emitted {} catalog-marker lines; expected exactly one",
                matching.len()
            ))
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../tests/verify/evidence/acceptance_catalog/mod.rs"]
mod tests;
