use std::collections::{BTreeMap, HashMap};
use std::ffi::OsString;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

use acacia_asset::{
    AssetKey, AssetRegistryError, ImportActionIdentity, ImportAnalysis, ImportAnalyzeRequest, ImportAssetDependency,
    ImportManifest, ImportPrimaryInput, ImportSourceInput, ImporterActionIdentity, ImporterCatalogEntry,
};
use acacia_core::AssetId;

use crate::source_hashes::SourceHashes;

pub(crate) struct ValidatedActionRequest {
    asset_root: PathBuf,
    primary_path: PathBuf,
    primary_key: AssetKey,
}

pub(crate) fn validate_action_request(
    request: &ImportAnalyzeRequest,
) -> Result<ValidatedActionRequest, AssetRegistryError> {
    let asset_root = canonical_asset_root(Path::new(request.asset_root()))?;
    let primary_path = canonical_existing_input(Path::new(request.source_path()), &asset_root, "primary source")?;
    let project_path = project_path_for_input(&primary_path, &asset_root)?;
    let primary_key = if is_key_of(request.source_key(), &project_path) {
        request.source_key().clone()
    } else {
        project_key(project_path)?
    };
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
    source_hashes: &SourceHashes,
) -> Result<ImportActionIdentity, AssetRegistryError> {
    analysis.validate_for(request)?;

    let content_sha256 = source_hashes.hash(&validated.primary_key, &validated.primary_path)?;
    let primary = ImportPrimaryInput::new(request.asset_id(), validated.primary_key, content_sha256)
        .map_err(action_identity_error)?;

    let mut claimed_inputs = BTreeMap::new();
    for path in analysis.claimed_sources() {
        let key = project_key_for_declared_input(path, &validated.asset_root)?;
        claimed_inputs.insert(key, ());
    }

    let mut source_inputs = Vec::with_capacity(analysis.source_inputs().len());
    for path in analysis.source_inputs() {
        let (key, digest) = materialize_source_input(path, &validated.asset_root, source_hashes)?;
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
                manifest.output(*asset_id).map(|output| output.object_sha256.clone()),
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

fn canonical_existing_input(path: &Path, asset_root: &Path, kind: &str) -> Result<PathBuf, AssetRegistryError> {
    require_absolute_normalized_path(path, kind)?;
    let canonical = path.canonicalize()?;
    require_under_asset_root(&canonical, asset_root, kind)?;
    require_regular_file(&canonical, kind)?;
    Ok(canonical)
}

fn materialize_source_input(
    path: &Path,
    asset_root: &Path,
    source_hashes: &SourceHashes,
) -> Result<(AssetKey, Option<acacia_asset::Sha256Digest>), AssetRegistryError> {
    require_absolute_normalized_path(path, "additional source input")?;
    match path.canonicalize() {
        Ok(canonical) => {
            require_under_asset_root(&canonical, asset_root, "additional source input")?;
            require_regular_file(&canonical, "additional source input")?;
            let key = project_key_for_input(&canonical, asset_root)?;
            let content_sha256 = source_hashes.hash(&key, &canonical)?;
            Ok((key, Some(content_sha256)))
        }
        Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
            let canonical = canonical_missing_input(path, asset_root, "additional source input")?;
            let key = project_key_for_input(&canonical, asset_root)?;
            source_hashes.forget(&key);
            Ok((key, None))
        }
        Err(error) => Err(error.into()),
    }
}

fn project_key_for_declared_input(path: &Path, asset_root: &Path) -> Result<AssetKey, AssetRegistryError> {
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

/// Whether `key` is the one `project_key` makes of `project_path`, seen
/// without making it.
fn is_key_of(key: &AssetKey, project_path: &str) -> bool {
    key.scheme() == "project" && key.fragment().is_none() && key.path_without_scheme() == project_path
}

fn project_key(project_path: String) -> Result<AssetKey, AssetRegistryError> {
    AssetKey::project(project_path).map_err(|error| AssetRegistryError::InvalidAssetKey(error.to_string()))
}

fn project_key_for_input(path: &Path, asset_root: &Path) -> Result<AssetKey, AssetRegistryError> {
    project_key(project_path_for_input(path, asset_root)?)
}

fn project_path_for_input(path: &Path, asset_root: &Path) -> Result<String, AssetRegistryError> {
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
    Ok(format!("assets/{relative}"))
}

fn canonical_missing_input(path: &Path, asset_root: &Path, kind: &str) -> Result<PathBuf, AssetRegistryError> {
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
            Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
                let component = ancestor.file_name().ok_or_else(|| {
                    AssetRegistryError::Import(format!("{kind} `{}` has no existing ancestor", path.display()))
                })?;
                suffix.push(component.to_owned());
                ancestor = ancestor.parent().ok_or_else(|| {
                    AssetRegistryError::Import(format!("{kind} `{}` has no existing ancestor", path.display()))
                })?;
            }
            Err(error) => return Err(error.into()),
        }
    }
}

fn require_under_asset_root(path: &Path, asset_root: &Path, kind: &str) -> Result<(), AssetRegistryError> {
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
#[path = "../tests/pipeline/action/mod.rs"]
mod tests;
