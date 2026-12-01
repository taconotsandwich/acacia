use std::path::{Path, PathBuf};

use acacia_asset::AssetRegistryError;

/// Canonicalize `candidate` and confirm it names a regular file strictly inside `asset_root`.
pub fn canonical_source_input(
    candidate: &Path,
    asset_root: &Path,
    root_label: &str,
    kind: &str,
) -> Result<PathBuf, AssetRegistryError> {
    let canonical_root = asset_root.canonicalize().map_err(|error| {
        AssetRegistryError::Import(format!(
            "failed to resolve {root_label} `{}`: {error}",
            asset_root.display()
        ))
    })?;
    if canonical_root != asset_root {
        return Err(AssetRegistryError::Import(format!(
            "{root_label} `{}` is not canonical; expected `{}`",
            asset_root.display(),
            canonical_root.display()
        )));
    }

    let canonical = candidate.canonicalize().map_err(|error| {
        AssetRegistryError::Import(format!(
            "failed to resolve {kind} at `{}`: {error}",
            candidate.display()
        ))
    })?;
    if canonical == canonical_root || !canonical.starts_with(&canonical_root) {
        return Err(AssetRegistryError::Import(format!(
            "{kind} `{}` is outside {root_label} `{}`",
            canonical.display(),
            canonical_root.display()
        )));
    }
    if !canonical.metadata()?.is_file() {
        return Err(AssetRegistryError::Import(format!(
            "{kind} `{}` must be a regular file",
            canonical.display()
        )));
    }
    Ok(canonical)
}

#[cfg(test)]
#[path = "tests/source_path/mod.rs"]
mod tests;
