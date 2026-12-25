use alloc::collections::BTreeSet;

use super::ImporterMetadata;

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum ImporterCatalogError {
    #[error("importer id must not be empty")]
    EmptyId,
    #[error("importer id `{id}` is malformed")]
    MalformedId { id: String },
    #[error("importer `{id}` must declare a non-empty algorithm identity")]
    EmptyAlgorithmIdentity { id: String },
    #[error("importer `{id}` must declare a canonical algorithm identity")]
    NonCanonicalAlgorithmIdentity { id: String },
    #[error("importer `{id}` must declare a non-empty package")]
    EmptyPackage { id: String },
    #[error("importer `{id}` declares malformed package `{package}`")]
    MalformedPackage { id: String, package: String },
    #[error("importer `{id}` must declare at least one extension")]
    EmptyExtensions { id: String },
    #[error("importer `{id}` declares malformed extension `{extension}`")]
    MalformedExtension { id: String, extension: String },
    #[error("importer `{id}` declares extension `{extension}` more than once")]
    DuplicateDeclaredExtension { id: String, extension: String },
    #[error("importer `{id}` restricts unowned extension `{extension}` to editor folders")]
    InvalidEditorOnlyExtension { id: String, extension: String },
    #[error("importer id `{id}` is already registered")]
    DuplicateImporterId { id: String },
    #[error(
        "extension `{extension}` is already owned by importer `{owner_id}` and cannot also be owned by `{contender_id}`"
    )]
    DuplicateExtensionOwner {
        extension: String,
        owner_id: String,
        contender_id: String,
    },
    #[error("importer `{id}` has invalid default settings: {source}")]
    InvalidSettingsDefaults {
        id: String,
        source: crate::ImporterSettingsError,
    },
    #[error("importer catalog engine identity must be nonempty and canonical")]
    NonCanonicalEngineIdentity,
    #[error("script crate `{key}` is not a directory below the project's assets")]
    InvalidScriptCrate { key: String },
}

pub fn validate_engine_identity(engine_identity: &str) -> Result<(), ImporterCatalogError> {
    if engine_identity.is_empty()
        || engine_identity.trim() != engine_identity
        || engine_identity.chars().any(char::is_control)
    {
        return Err(ImporterCatalogError::NonCanonicalEngineIdentity);
    }
    Ok(())
}

pub(super) fn validate_importer_metadata(metadata: &mut ImporterMetadata) -> Result<(), ImporterCatalogError> {
    let id = metadata.id.clone();
    if id.is_empty() {
        return Err(ImporterCatalogError::EmptyId);
    }
    if !is_canonical_importer_token(&id) {
        return Err(ImporterCatalogError::MalformedId { id });
    }
    if metadata.algorithm_version.is_empty() {
        return Err(ImporterCatalogError::EmptyAlgorithmIdentity { id });
    }
    if metadata.algorithm_version.trim() != metadata.algorithm_version
        || metadata.algorithm_version.chars().any(char::is_control)
    {
        return Err(ImporterCatalogError::NonCanonicalAlgorithmIdentity { id });
    }
    if metadata.package.is_empty() {
        return Err(ImporterCatalogError::EmptyPackage { id });
    }
    if !is_canonical_importer_token(&metadata.package) {
        return Err(ImporterCatalogError::MalformedPackage {
            id,
            package: metadata.package.clone(),
        });
    }
    if metadata.extensions.is_empty() {
        return Err(ImporterCatalogError::EmptyExtensions { id });
    }

    let mut declared = BTreeSet::new();
    let mut extensions = Vec::with_capacity(metadata.extensions.len());
    for extension in &metadata.extensions {
        let normalized =
            normalize_importer_extension(extension).ok_or_else(|| ImporterCatalogError::MalformedExtension {
                id: id.clone(),
                extension: extension.clone(),
            })?;
        if !declared.insert(normalized.clone()) {
            return Err(ImporterCatalogError::DuplicateDeclaredExtension {
                id,
                extension: normalized,
            });
        }
        extensions.push(normalized);
    }
    extensions.sort();
    metadata.extensions = extensions;
    Ok(())
}

pub(crate) fn is_canonical_importer_token(value: &str) -> bool {
    value.is_ascii()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_' | b'.' | b':'))
}

/// Canonicalizes one importer extension after an optional leading `.`.
///
/// Accepts non-empty ASCII alphanumeric, `-`, or `_` tokens after at most one
/// leading `.`, and returns the lowercase bare extension without `.`.
pub fn normalize_importer_extension(extension: &str) -> Option<String> {
    let bare = extension.strip_prefix('.').unwrap_or(extension);
    if bare.is_empty()
        || !bare.is_ascii()
        || !bare
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return None;
    }
    Some(bare.to_ascii_lowercase())
}
