use super::*;
use std::collections::HashMap;

fn request(asset: AssetId, digest: Option<crate::Sha256Digest>) -> ImportExecuteRequest {
    ImportExecuteRequest::new(
        action_identity(
            AssetId::new(),
            vec![ImportAssetDependency::new(asset, digest, Vec::new()).unwrap()],
        ),
        "/project/assets/source.bin",
        "/tmp/output",
        "/project/assets",
    )
    .unwrap()
}

#[test]
fn dependency_reads_are_pinned_and_locations_are_not_part_of_action_identity() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().canonicalize().unwrap().join("object");
    let bytes = b"imported skeleton";
    std::fs::write(&path, bytes).unwrap();
    let asset = AssetId::new();
    let request = request(asset, Some(crate::hash_bytes(bytes)));
    let identity = request.identity().clone();
    let request = request
        .with_dependency_objects(HashMap::from([(asset, path.clone())]))
        .unwrap();
    assert_eq!(request.identity(), &identity);
    assert_eq!(request.read_asset_dependency(asset).unwrap(), bytes);
    let decoded: ImportExecuteRequest =
        serde_json::from_slice(&serde_json::to_vec(&request).unwrap()).unwrap();
    assert_eq!(decoded.read_asset_dependency(asset).unwrap(), bytes);
    std::fs::write(&path, b"changed skeleton").unwrap();
    assert!(
        decoded
            .read_asset_dependency(asset)
            .unwrap_err()
            .to_string()
            .contains("object digest changed")
    );
}

#[test]
fn dependency_objects_reject_undeclared_unpinned_and_relative_inputs() {
    let asset = AssetId::new();
    let request = request(asset, Some(crate::hash_bytes(b"skeleton")));
    assert!(
        request
            .read_asset_dependency(AssetId::new())
            .unwrap_err()
            .to_string()
            .contains("not declared")
    );
    assert!(
        request
            .read_asset_dependency(asset)
            .unwrap_err()
            .to_string()
            .contains("no object available")
    );
    assert!(
        request
            .clone()
            .with_dependency_objects(HashMap::from([(AssetId::new(), "/tmp/object".into())]))
            .is_err()
    );
    for path in ["relative/object", "/tmp/../object"] {
        assert!(
            request
                .clone()
                .with_dependency_objects(HashMap::from([(asset, path.into())]))
                .is_err()
        );
    }
    let unpinned = self::request(asset, None);
    assert!(
        unpinned
            .with_dependency_objects(HashMap::from([(asset, "/tmp/object".into())]))
            .is_err()
    );
}
