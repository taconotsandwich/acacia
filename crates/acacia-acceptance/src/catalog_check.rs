use std::path::Path;

use crate::{
    CompleteAcceptanceCatalogQualification, PublishedAcceptanceCatalogArtifact,
    qualify_published_acceptance_catalog,
};

const ACCEPTANCE_CATALOG_PATHS: [&str; 7] = [
    "target/acacia-dev/evidence/acceptance-headless.ndjson",
    "target/acacia-dev/evidence/acceptance-network.ndjson",
    "target/acacia-dev/evidence/acceptance-editor.ndjson",
    "target/acacia-dev/evidence/acceptance-gpu.ndjson",
    "target/acacia-dev/evidence/acceptance-managed.ndjson",
    "target/acacia-dev/evidence/acceptance-platform-android-arm64.ndjson",
    "target/acacia-dev/evidence/acceptance-platform-web-wasm32.ndjson",
];

const MAX_EVIDENCE_BYTES: u64 = 16 * 1024 * 1024;

/// Qualifies the complete acceptance catalog from one host's partition
/// evidence, given as the exact ordered paths. Returns the catalog marker.
pub fn check_catalog_evidence(args: &[String]) -> Result<String, String> {
    let arguments = args.iter().map(String::as_str).collect::<Vec<_>>();
    require_exact_paths(&arguments)?;
    let qualification = qualify_paths(&crate::workspace_root()?, &arguments)?;
    Ok(qualification.marker())
}

fn qualify_paths(
    repository_root: &Path,
    paths: &[&str],
) -> Result<CompleteAcceptanceCatalogQualification, String> {
    require_exact_paths(paths)?;
    let artifacts = paths
        .iter()
        .map(|relative| {
            let path = repository_root.join(relative);
            let before = std::fs::metadata(&path)
                .map_err(|error| format!("inspect acceptance evidence {}: {error}", path.display()))?;
            if !before.is_file() || before.len() > MAX_EVIDENCE_BYTES {
                return Err(format!(
                    "acceptance evidence {} is not a regular file of at most {MAX_EVIDENCE_BYTES} bytes",
                    path.display()
                ));
            }
            let bytes = std::fs::read(&path)
                .map_err(|error| format!("read acceptance evidence {}: {error}", path.display()))?;
            let after = std::fs::metadata(&path).map_err(|error| {
                format!("reinspect acceptance evidence {}: {error}", path.display())
            })?;
            if before.len() != after.len() || after.len() != bytes.len() as u64 {
                return Err(format!(
                    "acceptance evidence {} changed while it was read",
                    path.display()
                ));
            }
            Ok(PublishedAcceptanceCatalogArtifact::new(*relative, bytes))
        })
        .collect::<Result<Vec<_>, String>>()?;
    qualify_published_acceptance_catalog(repository_root, artifacts)
        .map_err(|error| format!("qualify complete acceptance catalog: {error}"))
}

fn require_exact_paths(paths: &[&str]) -> Result<(), String> {
    if paths == ACCEPTANCE_CATALOG_PATHS {
        Ok(())
    } else {
        Err(format!(
            "catalog requires the exact ordered evidence paths {ACCEPTANCE_CATALOG_PATHS:?}; found {paths:?}"
        ))
    }
}

#[cfg(test)]
#[path = "tests/catalog_check/mod.rs"]
mod tests;
