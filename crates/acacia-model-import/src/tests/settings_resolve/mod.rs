use acacia_asset::{
    AssetKey, ImportActionIdentity, ImportAssetDependency, ImportExecuteRequest, ImportPrimaryInput, ImportTarget,
    ImporterActionIdentity, ImporterImplementation, ImporterSettings, hash_bytes,
};
use acacia_core::AssetId;

use super::resolve_optional;

#[test]
fn resolve_optional_maps_known_references_and_rejects_missing_ones() {
    let model_id = AssetId::new();
    let tex_id = AssetId::new();
    let identity = ImportActionIdentity::new(
        ImportPrimaryInput::new(
            model_id,
            AssetKey::project("assets/model.glb").unwrap(),
            hash_bytes(b"m"),
        )
        .unwrap(),
        Vec::new(),
        vec![ImportAssetDependency::new(tex_id, None, vec!["project://assets/tex.png".to_string()]).unwrap()],
        ImporterSettings::empty(),
        ImportTarget::default(),
        ImporterActionIdentity::new(
            "gltf",
            "1",
            "1",
            "acacia-gltf",
            "test-engine",
            ImporterImplementation::BuiltIn,
        )
        .unwrap(),
    )
    .unwrap();
    let request = ImportExecuteRequest::new(
        identity,
        "/project/assets/model.glb",
        "/project/cache",
        "/project/assets",
    )
    .expect("valid execute request");

    assert_eq!(resolve_optional(&request, "Body.albedo_texture", None).unwrap(), None);
    assert_eq!(
        resolve_optional(&request, "Body.albedo_texture", Some("project://assets/tex.png")).unwrap(),
        Some(tex_id)
    );
    resolve_optional(&request, "Body.albedo_texture", Some("project://assets/missing.png"))
        .expect_err("unresolved reference must fail");
}
