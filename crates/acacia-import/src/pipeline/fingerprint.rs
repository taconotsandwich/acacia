use std::path::{Path, PathBuf};

use acacia_asset::{
    hash_bytes, hash_file, AssetRegistryError, FingerprintInput, ImportTarget, ImporterMetadata,
    ImporterSettings, Sha256Digest,
};

pub(super) struct ComputedFingerprint {
    pub(super) value: Sha256Digest,
    pub(super) inputs: Vec<FingerprintInput>,
}

pub fn compose_importer_fingerprint_salt(
    metadata: &ImporterMetadata,
    settings: &ImporterSettings,
    source_salt: &str,
) -> String {
    let settings_hash = hash_bytes(&settings.canonical_bytes());
    format!(
        "id:{}|algorithm:{}|settings:{}|source:{}",
        metadata.id, metadata.algorithm_version, settings_hash, source_salt
    )
}

/// Compute the composite input fingerprint for an import:
/// `H(source_bytes || Σ input_file_bytes || importer_salt || target_fingerprint)`.
///
/// Missing inputs contribute a stable `missing` marker, so creating an optional
/// sidecar later changes the fingerprint even when the primary source does not.
pub fn compute_input_fingerprint(
    source_path: &Path,
    fingerprint_inputs: &[PathBuf],
    importer_salt: &str,
    target: &ImportTarget,
) -> Result<Sha256Digest, AssetRegistryError> {
    Ok(compute_fingerprint(source_path, fingerprint_inputs, importer_salt, target)?.value)
}

pub(super) fn compute_fingerprint(
    source_path: &Path,
    fingerprint_inputs: &[PathBuf],
    importer_salt: &str,
    target: &ImportTarget,
) -> Result<ComputedFingerprint, AssetRegistryError> {
    let source_hash = hash_file(source_path)?;
    let mut composite = String::new();
    composite.push_str(source_hash.as_str());
    composite.push('|');
    let mut inputs = vec![FingerprintInput {
        path: source_path.to_string_lossy().to_string(),
        content_hash: Some(source_hash),
    }];
    let mut sorted_inputs: Vec<&PathBuf> = fingerprint_inputs.iter().collect();
    sorted_inputs.sort();
    sorted_inputs.dedup();
    for path in sorted_inputs {
        composite.push_str(&path.to_string_lossy());
        composite.push(':');
        let content_hash = match hash_file(path) {
            Ok(hash) => {
                composite.push_str(hash.as_str());
                Some(hash)
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                composite.push_str("missing");
                None
            }
            Err(err) => return Err(AssetRegistryError::Io(err)),
        };
        inputs.push(FingerprintInput {
            path: path.to_string_lossy().to_string(),
            content_hash,
        });
        composite.push('|');
    }
    composite.push_str("ver:");
    composite.push_str(importer_salt);
    composite.push('|');
    composite.push_str("target:");
    let target_fingerprint = target.fingerprint();
    composite.push_str(target_fingerprint.as_str());
    Ok(ComputedFingerprint {
        value: hash_bytes(composite.as_bytes()),
        inputs,
    })
}
