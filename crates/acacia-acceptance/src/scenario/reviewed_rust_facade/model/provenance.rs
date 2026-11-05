use std::{fs, path::Path};

use super::{CargoMetadata, FACADE_PACKAGE, MetadataNodeDependency, MetadataPackage};

impl MetadataNodeDependency {
    fn is_compilation(&self) -> bool {
        self.dep_kinds.is_empty()
            || self.dep_kinds.iter().any(|kind| {
                kind.kind
                    .as_deref()
                    .is_none_or(|kind| matches!(kind, "normal" | "build"))
            })
    }
}

impl CargoMetadata {
    pub(in crate::scenario::reviewed_rust_facade) fn require_existing_engine_implementations(
        &self,
        crates_root: &Path,
    ) -> Result<(), String> {
        self.require_repository_first_party_provenance(crates_root)
    }

    pub(in crate::scenario::reviewed_rust_facade) fn require_repository_first_party_provenance(
        &self,
        crates_root: &Path,
    ) -> Result<(), String> {
        let canonical_root = fs::canonicalize(crates_root).map_err(|error| {
            format!(
                "canonicalize reviewed Acacia crates root {}: {error}",
                crates_root.display()
            )
        })?;
        if canonical_root != crates_root || !canonical_root.is_dir() {
            return Err(format!(
                "reviewed Acacia crates root {} is not a canonical directory",
                crates_root.display()
            ));
        }

        let root_id = self.root_package()?.id.as_str();
        let mut invalid = Vec::new();
        for package in self.compilation_closure_packages()? {
            if package.id == root_id || !is_first_party_package(&package.name) {
                continue;
            }
            validate_package_provenance(package, &canonical_root, &mut invalid);
        }
        if invalid.is_empty() {
            Ok(())
        } else {
            Err(format!(
                "linked first-party implementations lacked engine-crate provenance: {invalid:?}"
            ))
        }
    }

    fn compilation_closure_packages(&self) -> Result<Vec<&MetadataPackage>, String> {
        self.closure_ids(MetadataNodeDependency::is_compilation)?
            .iter()
            .map(|id| self.package(id))
            .collect()
    }
}

fn validate_package_provenance(
    package: &MetadataPackage,
    crates_root: &Path,
    invalid: &mut Vec<String>,
) {
    let canonical_manifest = match fs::canonicalize(&package.manifest_path) {
        Ok(path) => path,
        Err(error) => {
            invalid.push(format!(
                "{} manifest at {} ({error})",
                package.name,
                package.manifest_path.display()
            ));
            return;
        }
    };
    if !canonical_manifest.starts_with(crates_root) || !canonical_manifest.is_file() {
        invalid.push(format!(
            "{} manifest at {}",
            package.name,
            canonical_manifest.display()
        ));
        return;
    }
    let Some(package_root) = canonical_manifest.parent() else {
        invalid.push(format!(
            "{} manifest at {} has no crate directory",
            package.name,
            canonical_manifest.display()
        ));
        return;
    };
    if package.targets.is_empty() {
        invalid.push(format!("{} declares no Cargo targets", package.name));
        return;
    }
    for target in &package.targets {
        match fs::canonicalize(&target.src_path) {
            Ok(source) if source.is_file() && source.starts_with(package_root) => {}
            Ok(source) => invalid.push(format!(
                "{} target source at {}",
                package.name,
                source.display()
            )),
            Err(error) => invalid.push(format!(
                "{} target source at {} ({error})",
                package.name,
                target.src_path.display()
            )),
        }
    }
}

fn is_first_party_package(package: &str) -> bool {
    package == FACADE_PACKAGE || package.starts_with("acacia-")
}
