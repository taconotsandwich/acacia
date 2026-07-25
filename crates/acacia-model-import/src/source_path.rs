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
mod tests {
    use super::*;

    #[test]
    fn model_inputs_are_confined_to_canonical_asset_root() {
        let project = tempfile::tempdir().unwrap();
        let project = project.path().canonicalize().unwrap();
        let asset_root = project.join("assets");
        std::fs::create_dir(&asset_root).unwrap();
        let inside = asset_root.join("inside.bin");
        let outside = project.join("outside.bin");
        std::fs::write(&inside, b"inside").unwrap();
        std::fs::write(&outside, b"outside").unwrap();

        assert_eq!(
            canonical_model_source_input(&inside, &asset_root, "model input").unwrap(),
            inside
        );
        assert!(canonical_model_source_input(&outside, &asset_root, "model input").is_err());
        assert!(canonical_model_source_input(&asset_root, &asset_root, "model input").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn model_inputs_must_be_regular_files() {
        let project = tempfile::tempdir().unwrap();
        let asset_root = project.path().canonicalize().unwrap();
        let socket = asset_root.join("input.sock");
        let _listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();

        let error = canonical_model_source_input(&socket, &asset_root, "model input")
            .expect_err("socket is not a model source input");
        assert!(error.to_string().contains("must be a regular file"));
    }
}
