use std::path::{Path, PathBuf};

use acacia_asset::{hash_bytes, hash_file, AssetRegistryError, PlatformProfile};

/// Compute the composite input fingerprint for an import:
/// `H(source_bytes || Σ input_file_bytes || importer_version || profile_fingerprint)`.
///
/// Missing input files are simply skipped (importers may declare optional
/// siblings that do not exist yet). The pipeline still includes their absence
/// implicitly because the source bytes change every time a meaningful sibling
/// is created.
pub fn compute_input_fingerprint(
    source_path: &Path,
    input_files: &[PathBuf],
    importer_version: &str,
    profile: &PlatformProfile,
) -> Result<String, AssetRegistryError> {
    let source_hash = hash_file(source_path)?;
    let mut composite = String::new();
    composite.push_str(&source_hash);
    composite.push('|');
    let mut sorted_inputs: Vec<&PathBuf> = input_files.iter().collect();
    sorted_inputs.sort_by_key(|p| p.to_string_lossy().to_string());
    for path in sorted_inputs {
        composite.push_str(&path.to_string_lossy());
        composite.push(':');
        match hash_file(path) {
            Ok(hash) => composite.push_str(&hash),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => composite.push_str("missing"),
            Err(err) => return Err(AssetRegistryError::Io(err)),
        }
        composite.push('|');
    }
    composite.push_str("ver:");
    composite.push_str(importer_version);
    composite.push('|');
    composite.push_str("profile:");
    composite.push_str(&profile.fingerprint());
    Ok(hash_bytes(composite.as_bytes()))
}
