use std::path::{Path, PathBuf};

use acacia_asset::AssetRegistryError;

pub fn canonical_model_source_input(
    candidate: &Path,
    asset_root: &Path,
    kind: &str,
) -> Result<PathBuf, AssetRegistryError> {
    let canonical_root = asset_root.canonicalize().map_err(|error| {
        AssetRegistryError::Import(format!(
            "failed to resolve model asset root `{}`: {error}",
            asset_root.display()
        ))
    })?;
    if canonical_root != asset_root {
        return Err(AssetRegistryError::Import(format!(
            "model asset root `{}` is not canonical; expected `{}`",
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
            "{kind} `{}` is outside model asset root `{}`",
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
