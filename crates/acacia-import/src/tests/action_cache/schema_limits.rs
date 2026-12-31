use std::collections::BTreeMap;

use acacia_asset::{ImportManifest, ManifestOutput, hash_bytes};
use acacia_core::AssetId;

use super::super::ActionCacheError;
use super::super::schema::{
    ActionDescriptor, DESCRIPTOR_SCHEMA, MAX_DESCRIPTOR_BYTES, MAX_OBJECT_BYTES, ObjectDescriptor,
    canonical_descriptor_bytes, validate_fetched_descriptor,
};
use super::{empty_manifest, fixture_record};

#[test]
fn large_atomic_descriptor_above_one_mib_is_accepted() {
    let mut record = fixture_record(b"primary object");
    let primary_id = record.action.primary().asset_id();
    let source_key = record.action.primary().source_key().clone();
    for index in 0..10_000 {
        let fragment = format!("tile-{index:05}");
        record.outputs.push(ManifestOutput {
            asset_id: AssetId::subasset(primary_id, &fragment),
            subasset: Some(fragment.clone()),
            type_name: "TiledAtomicOutput".to_string(),
            object_sha256: hash_bytes(fragment.as_bytes()),
            dependencies: Vec::new(),
            references: Vec::new(),
        });
    }
    let mut canonical_manifest = ImportManifest::new(record.action.target().clone());
    canonical_manifest.upsert(record).expect("large atomic import record");
    let record = canonical_manifest
        .get(&source_key)
        .expect("canonical large atomic import record")
        .clone();
    let objects = record
        .outputs
        .iter()
        .map(|output| (output.object_sha256.clone(), 1_u64))
        .collect::<BTreeMap<_, _>>()
        .into_iter()
        .map(|(sha256, size_bytes)| ObjectDescriptor { sha256, size_bytes })
        .collect();
    let descriptor = ActionDescriptor {
        schema: DESCRIPTOR_SCHEMA,
        record: record.clone(),
        objects,
    };
    let bytes = canonical_descriptor_bytes(&descriptor).expect("canonical large descriptor");

    assert!(bytes.len() > 1024 * 1024);
    assert!(bytes.len() as u64 <= MAX_DESCRIPTOR_BYTES);
    let validated = validate_fetched_descriptor(&bytes, &record.action, &empty_manifest())
        .expect("large atomic descriptor within bounded ceiling");
    assert_eq!(validated.record.outputs.len(), 10_001);
}

#[test]
fn object_above_size_limit_is_rejected_by_descriptor_validation() {
    let record = fixture_record(b"primary object");
    let sha256 = record.outputs[0].object_sha256.clone();
    let descriptor = ActionDescriptor {
        schema: DESCRIPTOR_SCHEMA,
        record: record.clone(),
        objects: vec![ObjectDescriptor {
            sha256,
            size_bytes: MAX_OBJECT_BYTES + 1,
        }],
    };
    let bytes = canonical_descriptor_bytes(&descriptor).expect("canonical descriptor");
    let error = validate_fetched_descriptor(&bytes, &record.action, &empty_manifest())
        .expect_err("object larger than MAX_OBJECT_BYTES must fail");
    assert!(matches!(error, ActionCacheError::ObjectTooLarge { .. }), "{error:?}");
}
