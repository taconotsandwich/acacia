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
mod tests {
    use acacia_acceptance::COMPLETE_ACCEPTANCE_CATALOG_MARKER;

    use super::require_exact_catalog_marker;

    #[test]
    fn catalog_marker_prefix_is_not_a_per_partition_marker() {
        assert_ne!(
            COMPLETE_ACCEPTANCE_CATALOG_MARKER,
            acacia_acceptance::FINAL_MARKER
        );
    }

    #[test]
    fn exact_complete_catalog_marker_is_required_once() {
        let marker = format!(
            "{COMPLETE_ACCEPTANCE_CATALOG_MARKER} selected=2 passed=1 failed=1 unavailable=0 skipped=0 disputed=0 run_failures=0 targets=2"
        );
        assert!(require_exact_catalog_marker(&format!("setup\n{marker}\n"), &marker).is_ok());
        for output in [
            String::new(),
            format!("{marker} changed\n"),
            format!(" {marker}\n"),
            format!("{marker}\n{marker}\n"),
        ] {
            assert!(require_exact_catalog_marker(&output, &marker).is_err());
        }
    }
}
