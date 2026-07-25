use std::collections::{BTreeMap, HashMap};
use std::ffi::OsString;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

use acacia_asset::{
    hash_file, AssetKey, AssetRegistryError, ImportActionIdentity, ImportAnalysis,
    ImportAnalyzeRequest, ImportAssetDependency, ImportManifest, ImportPrimaryInput,
    ImportSourceInput, ImporterActionIdentity, ImporterCatalogEntry,
};
use acacia_core::AssetId;

pub(crate) struct ValidatedActionRequest {
    asset_root: PathBuf,
    primary_path: PathBuf,
    primary_key: AssetKey,
}

pub(crate) fn validate_action_request(
    request: &ImportAnalyzeRequest,
) -> Result<ValidatedActionRequest, AssetRegistryError> {
    let asset_root = canonical_asset_root(Path::new(request.asset_root()))?;
    let primary_path = canonical_existing_input(
        Path::new(request.source_path()),
        &asset_root,
        "primary source",
    )?;
    let primary_key = project_key_for_input(&primary_path, &asset_root)?;
    if &primary_key != request.source_key() {
        return Err(AssetRegistryError::Import(format!(
            "primary source path `{}` resolves to `{primary_key}`, not declared key `{}`",
            request.source_path(),
            request.source_key()
        )));
    }
    Ok(ValidatedActionRequest {
        asset_root,
        primary_path,
        primary_key,
    })
}

pub(crate) fn materialize_import_action(
    request: &ImportAnalyzeRequest,
    analysis: &ImportAnalysis,
    catalog_entry: &ImporterCatalogEntry,
    manifest: &ImportManifest,
    validated: ValidatedActionRequest,
) -> Result<ImportActionIdentity, AssetRegistryError> {
    analysis.validate_for(request)?;

    let primary = ImportPrimaryInput::new(
        request.asset_id(),
        validated.primary_key,
        hash_file(&validated.primary_path)?,
    )
    .map_err(action_identity_error)?;

    let mut claimed_inputs = BTreeMap::new();
    for path in analysis.claimed_sources() {
        let key = project_key_for_declared_input(path, &validated.asset_root)?;
        claimed_inputs.insert(key, ());
    }

    let mut source_inputs = Vec::with_capacity(analysis.source_inputs().len());
    for path in analysis.source_inputs() {
        let (key, digest) = materialize_source_input(path, &validated.asset_root)?;
        source_inputs.push(
            ImportSourceInput::new(key.clone(), digest, claimed_inputs.contains_key(&key))
                .map_err(action_identity_error)?,
        );
    }

    let mut references_by_asset = HashMap::<AssetId, Vec<String>>::new();
    for (reference, asset_id) in analysis.resolved_asset_references() {
        references_by_asset
            .entry(*asset_id)
            .or_default()
            .push(reference.clone());
    }
    let asset_dependencies = analysis
        .asset_dependencies()
        .iter()
        .map(|asset_id| {
            ImportAssetDependency::new(
                *asset_id,
                manifest
                    .output(*asset_id)
                    .map(|output| output.object_sha256.clone()),
                references_by_asset.remove(asset_id).unwrap_or_default(),
            )
            .map_err(action_identity_error)
        })
        .collect::<Result<Vec<_>, _>>()?;

    let metadata = catalog_entry.metadata();
    let importer = ImporterActionIdentity::new(
        metadata.id.clone(),
        metadata.algorithm_version.clone(),
        analysis.action_variant().to_owned(),
        metadata.package.clone(),
        catalog_entry.engine_identity().to_owned(),
        catalog_entry.implementation().clone(),
    )
    .map_err(action_identity_error)?;

    ImportActionIdentity::new(
        primary,
        source_inputs,
        asset_dependencies,
        request.settings().clone(),
        request.target().clone(),
        importer,
    )
    .map_err(action_identity_error)
}

fn canonical_asset_root(asset_root: &Path) -> Result<PathBuf, AssetRegistryError> {
    require_absolute_normalized_path(asset_root, "asset root")?;
    let canonical = asset_root.canonicalize()?;
    if !canonical.metadata()?.is_dir() {
        return Err(AssetRegistryError::Import(format!(
            "asset root `{}` must be a directory",
            asset_root.display()
        )));
    }
    Ok(canonical)
}

fn canonical_existing_input(
    path: &Path,
    asset_root: &Path,
    kind: &str,
) -> Result<PathBuf, AssetRegistryError> {
    require_absolute_normalized_path(path, kind)?;
    let canonical = path.canonicalize()?;
    require_under_asset_root(&canonical, asset_root, kind)?;
    require_regular_file(&canonical, kind)?;
    Ok(canonical)
}

fn materialize_source_input(
    path: &Path,
    asset_root: &Path,
) -> Result<(AssetKey, Option<acacia_asset::Sha256Digest>), AssetRegistryError> {
    require_absolute_normalized_path(path, "additional source input")?;
    match path.canonicalize() {
        Ok(canonical) => {
            require_under_asset_root(&canonical, asset_root, "additional source input")?;
            require_regular_file(&canonical, "additional source input")?;
            Ok((
                project_key_for_input(&canonical, asset_root)?,
                Some(hash_file(&canonical)?),
            ))
        }
        Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
            let canonical = canonical_missing_input(path, asset_root, "additional source input")?;
            Ok((project_key_for_input(&canonical, asset_root)?, None))
        }
        Err(error) => Err(error.into()),
    }
}

fn project_key_for_declared_input(
    path: &Path,
    asset_root: &Path,
) -> Result<AssetKey, AssetRegistryError> {
    require_absolute_normalized_path(path, "claimed source input")?;
    match path.canonicalize() {
        Ok(canonical) => {
            require_under_asset_root(&canonical, asset_root, "claimed source input")?;
            project_key_for_input(&canonical, asset_root)
        }
        Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
            let canonical = canonical_missing_input(path, asset_root, "claimed source input")?;
            project_key_for_input(&canonical, asset_root)
        }
        Err(error) => Err(error.into()),
    }
}

fn project_key_for_input(path: &Path, asset_root: &Path) -> Result<AssetKey, AssetRegistryError> {
    let relative = path.strip_prefix(asset_root).map_err(|_| {
        AssetRegistryError::Import(format!(
            "import input `{}` is outside asset root `{}`",
            path.display(),
            asset_root.display()
        ))
    })?;
    if relative.as_os_str().is_empty() {
        return Err(AssetRegistryError::Import(format!(
            "import input `{}` must name a file below the asset root",
            path.display()
        )));
    }
    let relative = super::paths::canonical_project_relative_path(relative, path, "import input")?;
    let project_path = format!("assets/{relative}");
    AssetKey::project(project_path)
        .map_err(|error| AssetRegistryError::InvalidAssetKey(error.to_string()))
}

fn canonical_missing_input(
    path: &Path,
    asset_root: &Path,
    kind: &str,
) -> Result<PathBuf, AssetRegistryError> {
    require_absolute_normalized_path(path, kind)?;
    let mut ancestor = path;
    let mut suffix = Vec::<OsString>::new();
    loop {
        match ancestor.canonicalize() {
            Ok(canonical) => {
                if !canonical.starts_with(asset_root) {
                    return Err(AssetRegistryError::Import(format!(
                        "{kind} `{}` escapes asset root `{}` through ancestor `{}`",
                        path.display(),
                        asset_root.display(),
                        ancestor.display()
                    )));
                }
                if !canonical.metadata()?.is_dir() {
                    return Err(AssetRegistryError::Import(format!(
                        "{kind} ancestor `{}` must be a directory",
                        canonical.display()
                    )));
                }
                let mut resolved = canonical;
                for component in suffix.iter().rev() {
                    resolved.push(component);
                }
                require_under_asset_root(&resolved, asset_root, kind)?;
                return Ok(resolved);
            }
            Err(error)
                if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) =>
            {
                let component = ancestor.file_name().ok_or_else(|| {
                    AssetRegistryError::Import(format!(
                        "{kind} `{}` has no existing ancestor",
                        path.display()
                    ))
                })?;
                suffix.push(component.to_owned());
                ancestor = ancestor.parent().ok_or_else(|| {
                    AssetRegistryError::Import(format!(
                        "{kind} `{}` has no existing ancestor",
                        path.display()
                    ))
                })?;
            }
            Err(error) => return Err(error.into()),
        }
    }
}

fn require_under_asset_root(
    path: &Path,
    asset_root: &Path,
    kind: &str,
) -> Result<(), AssetRegistryError> {
    if path.starts_with(asset_root) && path != asset_root {
        return Ok(());
    }
    Err(AssetRegistryError::Import(format!(
        "{kind} `{}` is outside asset root `{}`",
        path.display(),
        asset_root.display()
    )))
}

fn require_regular_file(path: &Path, kind: &str) -> Result<(), AssetRegistryError> {
    if path.metadata()?.is_file() {
        return Ok(());
    }
    Err(AssetRegistryError::Import(format!(
        "{kind} `{}` must be a regular file",
        path.display()
    )))
}

fn require_absolute_normalized_path(path: &Path, kind: &str) -> Result<(), AssetRegistryError> {
    if !path.is_absolute()
        || path
            .components()
            .any(|component| matches!(component, Component::CurDir | Component::ParentDir))
    {
        return Err(AssetRegistryError::Import(format!(
            "{kind} `{}` must be an absolute normalized path",
            path.display()
        )));
    }
    Ok(())
}

fn action_identity_error(error: impl std::fmt::Display) -> AssetRegistryError {
    AssetRegistryError::Import(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn project_keys_normalize_platform_separators() {
        let asset_root = Path::new(r"C:\project\assets");
        let input = asset_root.join(r"nested\optional.meta");
        assert_eq!(
            project_key_for_input(&input, asset_root).unwrap().as_str(),
            "project://assets/nested/optional.meta"
        );
    }

    #[cfg(not(windows))]
    #[test]
    fn project_keys_reject_unix_backslash_collisions() {
        let asset_root = Path::new("/project/assets");
        let slash = asset_root.join("nested/optional.meta");
        let backslash = asset_root.join(r"nested\optional.meta");
        assert_eq!(
            project_key_for_input(&slash, asset_root).unwrap().as_str(),
            "project://assets/nested/optional.meta"
        );
        let error = project_key_for_input(&backslash, asset_root)
            .expect_err("Unix backslash name must not alias a path separator");
        assert!(error.to_string().contains("contains a backslash"));
    }

    #[cfg(unix)]
    #[test]
    fn missing_input_rejects_symlink_escape() {
        let temp = tempfile::tempdir().unwrap();
        let asset_root = temp.path().canonicalize().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let link = asset_root.join("link");
        std::os::unix::fs::symlink(outside.path(), &link).unwrap();

        let error = canonical_missing_input(
            &link.join("missing.meta"),
            &asset_root,
            "additional source input",
        )
        .expect_err("an input cannot escape through a symlinked ancestor");
        assert!(error.to_string().contains("escapes asset root"));
    }

    #[cfg(unix)]
    #[test]
    fn existing_input_rejects_symlink_escape() {
        let temp = tempfile::tempdir().unwrap();
        let asset_root = temp.path().canonicalize().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let outside_file = outside.path().join("outside.bin");
        std::fs::write(&outside_file, b"outside").unwrap();
        let link = asset_root.join("linked.bin");
        std::os::unix::fs::symlink(&outside_file, &link).unwrap();

        let error = canonical_existing_input(&link, &asset_root, "primary source")
            .expect_err("an existing input cannot escape through a symlink");
        assert!(error.to_string().contains("outside asset root"));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_system_aliases_resolve_to_one_action_input_identity() {
        let temp = tempfile::tempdir_in("/tmp").unwrap();
        let alias_root = temp.path().to_path_buf();
        let asset_root = alias_root.canonicalize().unwrap();
        assert_ne!(alias_root, asset_root);
        assert_eq!(canonical_asset_root(&alias_root).unwrap(), asset_root);

        let source = asset_root.join("source.bin");
        std::fs::write(&source, b"source").unwrap();
        let alias_source = alias_root.join("source.bin");
        assert_eq!(
            canonical_existing_input(&alias_source, &asset_root, "primary source").unwrap(),
            source
        );

        let expected_key = AssetKey::project("assets/source.bin").unwrap();
        let (source_key, digest) = materialize_source_input(&alias_source, &asset_root).unwrap();
        assert_eq!(source_key, expected_key);
        assert_eq!(digest, Some(hash_file(&source).unwrap()));
        assert_eq!(
            project_key_for_declared_input(&alias_source, &asset_root).unwrap(),
            expected_key
        );

        let alias_missing = alias_root.join("optional.meta");
        let expected_missing_key = AssetKey::project("assets/optional.meta").unwrap();
        let (missing_key, digest) = materialize_source_input(&alias_missing, &asset_root).unwrap();
        assert_eq!(missing_key, expected_missing_key);
        assert_eq!(digest, None);
        assert_eq!(
            project_key_for_declared_input(&alias_missing, &asset_root).unwrap(),
            expected_missing_key
        );
    }

    #[cfg(unix)]
    #[test]
    fn existing_inputs_must_be_regular_files() {
        let temp = tempfile::tempdir().unwrap();
        let asset_root = temp.path().canonicalize().unwrap();
        let socket = asset_root.join("input.sock");
        let _listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();

        let primary_error = canonical_existing_input(&socket, &asset_root, "primary source")
            .expect_err("socket cannot be a primary source");
        assert!(primary_error.to_string().contains("must be a regular file"));

        let additional_error = materialize_source_input(&socket, &asset_root)
            .expect_err("socket cannot be an additional source");
        assert!(additional_error
            .to_string()
            .contains("must be a regular file"));
    }

    #[test]
    fn missing_input_requires_a_directory_ancestor() {
        let temp = tempfile::tempdir().unwrap();
        let asset_root = temp.path().canonicalize().unwrap();
        let regular_file = asset_root.join("not-a-directory");
        std::fs::write(&regular_file, b"file").unwrap();

        let error = canonical_missing_input(
            &regular_file.join("optional.meta"),
            &asset_root,
            "additional source input",
        )
        .expect_err("a missing input cannot descend from a regular file");
        assert!(error.to_string().contains("must be a directory"));
    }

    #[test]
    fn action_inputs_require_absolute_normalized_paths() {
        let temp = tempfile::tempdir().unwrap();
        let asset_root = temp.path().canonicalize().unwrap();
        for path in [
            PathBuf::from("relative.bin"),
            asset_root.join("nested/../source.bin"),
        ] {
            let error = canonical_existing_input(&path, &asset_root, "primary source")
                .expect_err("noncanonical spelling must be rejected");
            assert!(error.to_string().contains("absolute normalized path"));
        }
    }
}
