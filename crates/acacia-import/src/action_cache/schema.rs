use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use acacia_asset::{ImportActionIdentity, ImportManifest, ImportRecord, Sha256Digest, hash_file};
use serde::{Deserialize, Serialize};

use super::ActionCacheError;

pub(super) const DESCRIPTOR_SCHEMA: u32 = 1;
pub(super) const MAX_DESCRIPTOR_BYTES: u64 = 64 * 1024 * 1024;
pub(super) const MAX_OBJECT_BYTES: u64 = 64 * 1024 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ActionDescriptor {
    pub(super) schema: u32,
    pub(super) record: ImportRecord,
    pub(super) objects: Vec<ObjectDescriptor>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ObjectDescriptor {
    pub(super) sha256: Sha256Digest,
    pub(super) size_bytes: u64,
}

pub(super) struct LocalObject {
    pub(super) descriptor: ObjectDescriptor,
    pub(super) path: PathBuf,
}

pub(super) fn validate_fetched_descriptor(
    bytes: &[u8],
    action: &ImportActionIdentity,
    manifest: &ImportManifest,
) -> Result<ActionDescriptor, ActionCacheError> {
    let descriptor: ActionDescriptor = serde_json::from_slice(bytes)
        .map_err(|error| ActionCacheError::InvalidDescriptor(error.to_string()))?;
    if descriptor.schema != DESCRIPTOR_SCHEMA {
        return Err(ActionCacheError::InvalidDescriptor(format!(
            "unsupported schema {}",
            descriptor.schema
        )));
    }
    if canonical_descriptor_bytes(&descriptor)? != bytes {
        return Err(ActionCacheError::InvalidDescriptor(
            "descriptor JSON is not canonical compact encoding".to_string(),
        ));
    }
    if descriptor.record.action != *action {
        return Err(ActionCacheError::InvalidDescriptor(
            "record action does not match the requested action".to_string(),
        ));
    }
    validate_record_intrinsic(&descriptor.record)?;
    let mut current = manifest.clone();
    current
        .upsert(descriptor.record.clone())
        .map_err(|error| ActionCacheError::InvalidRecord(error.to_string()))?;
    validate_descriptor_objects(&descriptor)?;
    Ok(descriptor)
}

pub(super) fn validate_record_intrinsic(record: &ImportRecord) -> Result<(), ActionCacheError> {
    let key = record.action.primary().source_key().clone();
    let mut manifest = ImportManifest::new(record.action.target().clone());
    manifest
        .upsert(record.clone())
        .map_err(|error| ActionCacheError::InvalidRecord(error.to_string()))?;
    if manifest.get(&key) != Some(record) {
        return Err(ActionCacheError::InvalidRecord(
            "record is not in canonical manifest order".to_string(),
        ));
    }
    Ok(())
}

pub(super) fn canonical_descriptor_bytes(
    descriptor: &ActionDescriptor,
) -> Result<Vec<u8>, ActionCacheError> {
    serde_json::to_vec(descriptor)
        .map_err(|error| ActionCacheError::InvalidDescriptor(error.to_string()))
}

pub(super) fn local_objects(
    record: &ImportRecord,
    output_paths: &[PathBuf],
) -> Result<BTreeMap<Sha256Digest, LocalObject>, ActionCacheError> {
    let expected = record
        .outputs
        .iter()
        .map(|output| output.object_sha256.clone())
        .collect::<BTreeSet<_>>();
    let mut objects: BTreeMap<Sha256Digest, LocalObject> = BTreeMap::new();
    for path in output_paths {
        let metadata = std::fs::symlink_metadata(path).map_err(|source| ActionCacheError::Io {
            operation: "inspect cached output",
            source,
        })?;
        if !metadata.file_type().is_file() || metadata.file_type().is_symlink() {
            return Err(ActionCacheError::InvalidRecord(
                "cached output path is not a regular non-symlink file".to_string(),
            ));
        }
        let digest = hash_file(path).map_err(|source| ActionCacheError::Io {
            operation: "hash cached output",
            source,
        })?;
        let descriptor = ObjectDescriptor {
            sha256: digest.clone(),
            size_bytes: metadata.len(),
        };
        validate_object_limit(&descriptor)?;
        if !expected.contains(&digest) {
            return Err(ActionCacheError::ObjectSetMismatch);
        }
        match objects.get(&digest) {
            Some(existing) if existing.descriptor.size_bytes != descriptor.size_bytes => {
                return Err(ActionCacheError::ObjectSetMismatch);
            }
            Some(_) => {}
            None => {
                objects.insert(
                    digest,
                    LocalObject {
                        descriptor,
                        path: path.clone(),
                    },
                );
            }
        }
    }
    if objects.keys().cloned().collect::<BTreeSet<_>>() != expected {
        return Err(ActionCacheError::ObjectSetMismatch);
    }
    Ok(objects)
}

pub(super) fn validate_object_limit(object: &ObjectDescriptor) -> Result<(), ActionCacheError> {
    if object.size_bytes > MAX_OBJECT_BYTES {
        return Err(ActionCacheError::ObjectTooLarge {
            sha256: object.sha256.clone(),
            size_bytes: object.size_bytes,
            limit_bytes: MAX_OBJECT_BYTES,
        });
    }
    Ok(())
}

fn validate_descriptor_objects(descriptor: &ActionDescriptor) -> Result<(), ActionCacheError> {
    let expected = descriptor
        .record
        .outputs
        .iter()
        .map(|output| output.object_sha256.clone())
        .collect::<BTreeSet<_>>();
    let mut previous: Option<&Sha256Digest> = None;
    let mut actual = BTreeSet::new();
    for object in &descriptor.objects {
        validate_object_limit(object)?;
        if previous.is_some_and(|digest| digest >= &object.sha256) {
            return Err(ActionCacheError::InvalidDescriptor(
                "object set must be strictly sorted and deduplicated".to_string(),
            ));
        }
        previous = Some(&object.sha256);
        actual.insert(object.sha256.clone());
    }
    if actual != expected {
        return Err(ActionCacheError::ObjectSetMismatch);
    }
    Ok(())
}

pub(super) fn require_output_directory(path: &Path) -> Result<(), ActionCacheError> {
    let metadata = std::fs::symlink_metadata(path).map_err(|source| ActionCacheError::Io {
        operation: "inspect cache output directory",
        source,
    })?;
    if !metadata.file_type().is_dir() || metadata.file_type().is_symlink() {
        return Err(ActionCacheError::InvalidRecord(
            "cache output directory is not an existing non-symlink directory".to_string(),
        ));
    }
    Ok(())
}
