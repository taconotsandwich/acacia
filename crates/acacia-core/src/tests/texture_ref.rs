use std::collections::HashSet;

use super::*;
use crate::engine::{
    TextureAssetType, TextureRefWireError, texture_ref_from_parts, texture_ref_from_wire, texture_ref_parts,
    texture_ref_to_wire,
};
use crate::{Asset, AssetId, Resource};

struct ImageAsset;

impl Resource for ImageAsset {}
impl Asset for ImageAsset {
    const TYPE_NAME: &'static str = "test.texture_ref.image";
}
impl TextureAssetType for ImageAsset {
    const KIND: TextureKind = TextureKind::Texture;
}

struct TargetAsset;

impl Resource for TargetAsset {}
impl Asset for TargetAsset {
    const TYPE_NAME: &'static str = "test.texture_ref.target";
}
impl TextureAssetType for TargetAsset {
    const KIND: TextureKind = TextureKind::RenderTexture;
}

fn id(byte: u8) -> AssetId {
    crate::engine::asset_id_from_bytes([byte; 16])
}

#[test]
fn the_nil_reference_is_the_default_and_names_no_kind() {
    assert_eq!(TextureRef::default(), TextureRef::nil());
    assert!(TextureRef::nil().is_nil());
    assert_eq!(TextureRef::nil().kind(), None);
    assert_eq!(texture_ref_parts(TextureRef::nil()), TextureRefParts::Nil);
    assert_eq!(TextureRefParts::default(), TextureRefParts::Nil);
}

#[test]
fn each_part_gives_its_kind_and_splits_back_unchanged() {
    for (parts, kind) in [
        (TextureRefParts::Texture(id(1)), TextureKind::Texture),
        (TextureRefParts::RenderTexture(id(2)), TextureKind::RenderTexture),
        (TextureRefParts::RuntimeTexture(3), TextureKind::RuntimeTexture),
        (
            TextureRefParts::RuntimeRenderTexture(4),
            TextureKind::RuntimeRenderTexture,
        ),
    ] {
        let texture = texture_ref_from_parts(parts);
        assert!(!texture.is_nil(), "{parts:?}");
        assert_eq!(texture.kind(), Some(kind), "{parts:?}");
        assert_eq!(texture_ref_parts(texture), parts);
    }
    assert!(texture_ref_from_parts(TextureRefParts::Nil).is_nil());
}

#[test]
fn a_typed_asset_reference_names_the_kind_its_seal_states() {
    let image = TextureRef::from(AssetRef::<ImageAsset>::new(id(7)));
    assert_eq!(texture_ref_parts(image), TextureRefParts::Texture(id(7)));
    assert_eq!(image.kind(), Some(TextureKind::Texture));

    let target = TextureRef::from(AssetRef::<TargetAsset>::new(id(7)));
    assert_eq!(texture_ref_parts(target), TextureRefParts::RenderTexture(id(7)));
    assert_eq!(target.kind(), Some(TextureKind::RenderTexture));
}

#[test]
fn a_nil_asset_reference_gives_the_nil_texture_reference() {
    assert!(TextureRef::from(AssetRef::<ImageAsset>::nil()).is_nil());
    assert!(TextureRef::from(AssetRef::<TargetAsset>::nil()).is_nil());
}

#[test]
fn equality_and_hashing_follow_kind_and_payload() {
    let same_id_asset = texture_ref_from_parts(TextureRefParts::Texture(id(9)));
    let same_id_target = texture_ref_from_parts(TextureRefParts::RenderTexture(id(9)));
    let runtime = texture_ref_from_parts(TextureRefParts::RuntimeTexture(9));
    let render = texture_ref_from_parts(TextureRefParts::RuntimeRenderTexture(9));
    assert_eq!(same_id_asset, TextureRef::from(AssetRef::<ImageAsset>::new(id(9))));
    assert_ne!(same_id_asset, same_id_target);
    assert_ne!(runtime, render);
    assert_ne!(runtime, texture_ref_from_parts(TextureRefParts::RuntimeTexture(10)));

    let distinct: HashSet<TextureRef> = [
        TextureRef::nil(),
        same_id_asset,
        same_id_target,
        runtime,
        render,
        same_id_asset,
    ]
    .into();
    assert_eq!(distinct.len(), 5);
}

#[test]
fn every_form_round_trips_through_its_wire_fields() {
    for parts in [
        TextureRefParts::Nil,
        TextureRefParts::Texture(id(1)),
        TextureRefParts::RenderTexture(id(2)),
        TextureRefParts::RuntimeTexture(0x0000_0003_0000_0001),
        TextureRefParts::RuntimeRenderTexture(0x0000_0004_0000_0002),
    ] {
        let texture = texture_ref_from_parts(parts);
        let (kind, handle, asset_id) = texture_ref_to_wire(texture);
        assert_eq!(texture_ref_from_wire(kind, handle, asset_id), Ok(texture), "{parts:?}");
    }
}

#[test]
fn the_wire_kind_byte_is_the_csharp_texture_kind() {
    let wire = |parts| texture_ref_to_wire(texture_ref_from_parts(parts));
    assert_eq!(wire(TextureRefParts::Nil), (0, 0, AssetId::NIL));
    assert_eq!(wire(TextureRefParts::Texture(id(1))), (1, 0, id(1)));
    assert_eq!(wire(TextureRefParts::RenderTexture(id(2))), (2, 0, id(2)));
    assert_eq!(
        wire(TextureRefParts::RuntimeTexture(7 << 32)),
        (3, 7 << 32, AssetId::NIL)
    );
    assert_eq!(
        wire(TextureRefParts::RuntimeRenderTexture(7 << 32)),
        (4, 7 << 32, AssetId::NIL)
    );
}

#[test]
fn wire_fields_no_texture_reference_writes_are_refused() {
    let some = id(5);
    let refused = [
        (5, 0, AssetId::NIL, TextureRefWireError::UnknownKind(5)),
        (255, 1, some, TextureRefWireError::UnknownKind(255)),
        (0, 7, AssetId::NIL, TextureRefWireError::EmptyWithPayload),
        (0, 0, some, TextureRefWireError::EmptyWithPayload),
        (1, 7, some, TextureRefWireError::AssetWithHandle),
        (2, 7, some, TextureRefWireError::AssetWithHandle),
        (1, 0, AssetId::NIL, TextureRefWireError::AssetWithoutId),
        (2, 0, AssetId::NIL, TextureRefWireError::AssetWithoutId),
        (3, 0, AssetId::NIL, TextureRefWireError::MissingHandle),
        (4, 0, AssetId::NIL, TextureRefWireError::MissingHandle),
        (3, 7, some, TextureRefWireError::HandleWithAssetId),
        (4, 7, some, TextureRefWireError::HandleWithAssetId),
    ];
    for (kind, handle, asset_id, error) in refused {
        assert_eq!(
            texture_ref_from_wire(kind, handle, asset_id),
            Err(error),
            "{kind} {handle} {asset_id:?}"
        );
    }
}
