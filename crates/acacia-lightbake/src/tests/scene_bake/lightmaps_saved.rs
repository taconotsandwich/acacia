use acacia_node::NODE_FILE_FORMAT as NODE_FORMAT;

use super::*;
use acacia_asset::{
    AssetKey, ImportActionIdentity, ImportPrimaryInput, ImportRecord, ImportTarget, ImporterActionIdentity,
    ImporterImplementation, ImporterSettings, ManifestOutput, ProjectImportStore, hash_bytes,
};
use acacia_core::Asset;

fn imported_mesh(project: &Path) -> AssetId {
    publish_mesh_output(project, &acacia_mesh::encode_mesh(&mesh()).unwrap()).0
}

/// Publish `bytes` as the imported output of an authored mesh, and answer its
/// id and the digest of the object.
fn publish_mesh_output(project: &Path, bytes: &[u8]) -> (AssetId, acacia_asset::Sha256Digest) {
    let mut write = ProjectImportStore::begin_write(project).unwrap();
    let id = write
        .registry_mut()
        .register_authored_source("assets/receiver.mesh", Mesh::TYPE_NAME)
        .unwrap();
    let target = ImportTarget::default();
    let savepoint = write.begin_savepoint().unwrap();
    let path = savepoint.output_dir().join("receiver.bin");
    std::fs::write(&path, bytes).unwrap();
    let prepared = savepoint.prepare(&[path]).unwrap();
    let digest = prepared.outputs().next().unwrap().object_sha256().to_owned();
    let action = ImportActionIdentity::new(
        ImportPrimaryInput::new(
            id,
            AssetKey::project("assets/receiver.mesh").unwrap(),
            hash_bytes(bytes),
        )
        .unwrap(),
        Vec::new(),
        Vec::new(),
        ImporterSettings::empty(),
        target.clone(),
        ImporterActionIdentity::new(
            "test",
            "1",
            "default",
            "acacia-mesh",
            "test-engine",
            ImporterImplementation::BuiltIn,
        )
        .unwrap(),
    )
    .unwrap();
    write
        .manifest_mut(&target)
        .upsert(ImportRecord {
            action,
            outputs: vec![ManifestOutput {
                asset_id: id,
                subasset: None,
                type_name: Mesh::TYPE_NAME.into(),
                object_sha256: digest.clone(),
                dependencies: Vec::new(),
                references: Vec::new(),
            }],
        })
        .unwrap();
    write.publish_savepoint(prepared).unwrap();
    write.commit().unwrap();
    (id, digest)
}

#[test]
fn saved_scene_lightmap_selection_scale_and_imported_mesh_reach_the_baker() {
    let folder = tempfile::tempdir().unwrap();
    let mesh_id = imported_mesh(folder.path());
    let path = folder.path().join("room.acacia");
    let source = format!(
        r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "room"
format_version = {NODE_FORMAT}

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Receiver"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.components.MeshFilter]
Mesh = "{mesh_id}"

[node.components.MeshRenderer]
GlobalIllumination = "Lightmap"
LightmapScale = 2.0
"#
    );
    std::fs::write(&path, &source).unwrap();
    let profile = LightingBakeProfile {
        samples: 4,
        bounces: 0,
        lightmap_texels_per_unit: 4,
        ..Default::default()
    };
    let baked = crate::bake_scene_lighting(folder.path(), &path, &profile, &crate::BakeControl::default()).unwrap();
    assert!(baked.warnings.is_empty(), "{:?}", baked.warnings);
    assert!(baked.volumes.is_empty());
    assert_eq!(baked.lightmaps.len(), 1);
    assert_eq!(baked.lightmaps[0].data.size(), [8, 8]);
    assert_eq!(baked.lightmaps[0].node, Uuid::from_u128(0x10));
    for i in 0..64 {
        let sample = acacia_light3d::engine::lightmap_data_sample(&baked.lightmaps[0].data, i).unwrap();
        assert_eq!(sample.validity, 1.0);
        assert_eq!(sample.l0, Vec3::ZERO);
    }
    baked.write().unwrap();
    assert_eq!(
        LightmapData::from_source(&std::fs::read_to_string(&baked.lightmaps[0].path).unwrap()).unwrap(),
        baked.lightmaps[0].data
    );
    std::fs::write(
        &path,
        source.replace(
            "GlobalIllumination = \"Lightmap\"",
            "GlobalIllumination = \"ProbeVolumes\"",
        ),
    )
    .unwrap();
    assert!(
        crate::bake_scene_lighting(folder.path(), &path, &profile, &crate::BakeControl::default())
            .unwrap()
            .lightmaps
            .is_empty()
    );
}

#[test]
fn a_mesh_whose_imported_output_does_not_decode_stops_the_bake_naming_its_object() {
    let folder = tempfile::tempdir().unwrap();
    let (mesh_id, digest) = publish_mesh_output(folder.path(), b"written by an older engine");
    let path = folder.path().join("room.acacia");
    let source = format!(
        r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "room"
format_version = {NODE_FORMAT}

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Receiver"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.components.MeshFilter]
Mesh = "{mesh_id}"

[node.components.MeshRenderer]
GlobalIllumination = "Lightmap"
LightmapScale = 1.0
"#
    );
    std::fs::write(&path, source).unwrap();

    let result = crate::bake_scene_lighting(
        folder.path(),
        &path,
        &LightingBakeProfile::default(),
        &crate::BakeControl::default(),
    );

    let Err(SceneBakeError::Undecodable(failed)) = result else {
        panic!("a mesh that does not decode stops the bake, got {result:?}");
    };
    assert_eq!((failed.asset_id, failed.object_sha256), (mesh_id, digest));
    assert!(
        failed
            .message
            .starts_with(&format!("the imported output of asset {mesh_id} does not decode: ")),
        "{}",
        failed.message
    );
}
