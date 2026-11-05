//! Filesystem loading and collision-checked cross-language merging.

use std::io::ErrorKind;
use std::path::Path;

use crate::project::{DATA_MANIFEST_FILE, NATIVE_DATA_MANIFEST_FILE};

use super::{DataAssetManifest, DataManifestError, DataTypeSchema, json};

pub(super) fn load(scripts_native_dir: &Path) -> Result<DataAssetManifest, DataManifestError> {
    let managed = load_optional(scripts_native_dir, DATA_MANIFEST_FILE, json::decode_managed)?;
    let native = load_optional(
        scripts_native_dir,
        NATIVE_DATA_MANIFEST_FILE,
        json::decode_native,
    )?;
    merge(managed, native)
}

fn load_optional(
    scripts_native_dir: &Path,
    file_name: &'static str,
    decode: fn(&str) -> Result<DataAssetManifest, DataManifestError>,
) -> Result<DataAssetManifest, DataManifestError> {
    let path = scripts_native_dir.join(file_name);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => {
            return Ok(DataAssetManifest::default());
        }
        Err(error) => {
            return Err(DataManifestError::Io {
                path: path.display().to_string(),
                message: error.to_string(),
            });
        }
    };
    decode(&text)
}

fn merge(
    mut managed: DataAssetManifest,
    native: DataAssetManifest,
) -> Result<DataAssetManifest, DataManifestError> {
    for managed_schema in &managed.types {
        for native_schema in &native.types {
            if let Some(key) = shared_lookup_key(managed_schema, native_schema) {
                return Err(DataManifestError::CrossLanguageCollision {
                    key: key.to_owned(),
                    managed_type: managed_schema.full_name.clone(),
                    managed_manifest: DATA_MANIFEST_FILE,
                    native_type: native_schema.full_name.clone(),
                    native_manifest: NATIVE_DATA_MANIFEST_FILE,
                });
            }
        }
    }
    managed.types.extend(native.types);
    Ok(managed)
}

fn shared_lookup_key<'a>(managed: &'a DataTypeSchema, native: &DataTypeSchema) -> Option<&'a str> {
    managed.lookup_keys().find(|managed_key| {
        native
            .lookup_keys()
            .any(|native_key| native_key == *managed_key)
    })
}
