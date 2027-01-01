use super::*;
use crate::engine::{MeshRefWireError, mesh_ref_from_parts, mesh_ref_from_wire, mesh_ref_parts, mesh_ref_to_wire};
use crate::{Asset, AssetId, Resource};

struct ModelAsset;

impl Resource for ModelAsset {}
impl Asset for ModelAsset {
    const TYPE_NAME: &'static str = "test.mesh_ref.model";
}
impl MeshAssetType for ModelAsset {}

const ASSET: AssetId = crate::engine::asset_id_from_bytes([7; 16]);
const HANDLE: u64 = (2 << 32) | 4;

#[test]
fn a_reference_names_nothing_an_asset_or_a_runtime_mesh() {
    assert_eq!(MeshRef::default(), MeshRef::nil());
    assert!(MeshRef::nil().is_nil());
    assert_eq!(MeshRef::nil().kind(), None);
    assert_eq!(MeshRef::from(AssetRef::<ModelAsset>::nil()), MeshRef::nil());

    let asset = MeshRef::from(AssetRef::<ModelAsset>::new(ASSET));
    assert!(!asset.is_nil());
    assert_eq!(asset.kind(), Some(MeshKind::Asset));
    assert_eq!(mesh_ref_parts(asset), MeshRefParts::Asset(ASSET));

    let runtime = mesh_ref_from_parts(MeshRefParts::Runtime(HANDLE));
    assert!(!runtime.is_nil());
    assert_eq!(runtime.kind(), Some(MeshKind::Runtime));
    assert_eq!(mesh_ref_parts(runtime), MeshRefParts::Runtime(HANDLE));
}

#[test]
fn every_reference_survives_the_wire() {
    for (parts, wire) in [
        (MeshRefParts::Nil, (0, 0, AssetId::NIL)),
        (MeshRefParts::Asset(ASSET), (1, 0, ASSET)),
        (MeshRefParts::Runtime(HANDLE), (2, HANDLE, AssetId::NIL)),
    ] {
        let mesh = mesh_ref_from_parts(parts);
        assert_eq!(mesh_ref_to_wire(mesh), wire);
        assert_eq!(mesh_ref_from_wire(wire.0, wire.1, wire.2), Ok(mesh));
    }
}

#[test]
fn wire_fields_that_contradict_their_kind_are_refused() {
    for (kind, handle, id, error) in [
        (0, 1, AssetId::NIL, MeshRefWireError::EmptyWithPayload),
        (0, 0, ASSET, MeshRefWireError::EmptyWithPayload),
        (1, 0, AssetId::NIL, MeshRefWireError::AssetWithoutId),
        (1, HANDLE, ASSET, MeshRefWireError::AssetWithHandle),
        (2, 0, AssetId::NIL, MeshRefWireError::MissingHandle),
        (2, 7, AssetId::NIL, MeshRefWireError::MissingHandle),
        (2, HANDLE, ASSET, MeshRefWireError::HandleWithAssetId),
        (9, 0, AssetId::NIL, MeshRefWireError::UnknownKind(9)),
    ] {
        assert_eq!(mesh_ref_from_wire(kind, handle, id), Err(error));
    }
}
