use std::path::Path;

use acacia_acceptance::{
    qualify_published_acceptance_catalog, CompleteAcceptanceCatalogQualification,
    PublishedAcceptanceCatalogArtifact,
};

pub(crate) const ACCEPTANCE_CATALOG_PATHS: [&str; 10] = [
    "target/acacia-dev/evidence/acceptance-headless.ndjson",
    "target/acacia-dev/evidence/acceptance-network.ndjson",
    "target/acacia-dev/evidence/acceptance-editor.ndjson",
    "target/acacia-dev/evidence/acceptance-gpu.ndjson",
    "target/acacia-dev/evidence/acceptance-managed.ndjson",
    "target/acacia-dev/evidence/acceptance-platform-android-arm64.ndjson",
    "target/acacia-dev/evidence/acceptance-platform-web-wasm32.ndjson",
    "target/acacia-dev/evidence/acceptance-platform-windows.ndjson",
    "target/acacia-dev/evidence/acceptance-platform-ios.ndjson",
    "target/acacia-dev/evidence/acceptance-platform-android.ndjson",
];

const MAX_EVIDENCE_BYTES: u64 = 16 * 1024 * 1024;

pub(crate) fn qualify(args: Vec<String>) -> Result<(), String> {
    let arguments = args.iter().map(String::as_str).collect::<Vec<_>>();
    require_exact_paths(&arguments)?;
    let qualification = qualify_paths(&crate::workspace_root()?, &arguments)?;
    println!("{}", qualification.marker());
    Ok(())
}

pub(crate) fn qualify_paths(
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
            "acceptance-catalog requires the exact ordered evidence paths {ACCEPTANCE_CATALOG_PATHS:?}; found {paths:?}"
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::{require_exact_paths, ACCEPTANCE_CATALOG_PATHS};

    #[test]
    fn complete_catalog_command_requires_every_exact_path_once_and_in_order() {
        assert!(require_exact_paths(&ACCEPTANCE_CATALOG_PATHS).is_ok());

        let mut missing = ACCEPTANCE_CATALOG_PATHS.to_vec();
        missing.pop();
        assert!(require_exact_paths(&missing).is_err());

        let mut duplicate = ACCEPTANCE_CATALOG_PATHS.to_vec();
        duplicate[9] = duplicate[8];
        assert!(require_exact_paths(&duplicate).is_err());

        let mut reordered = ACCEPTANCE_CATALOG_PATHS;
        reordered.swap(0, 1);
        assert!(require_exact_paths(&reordered).is_err());
    }
}
