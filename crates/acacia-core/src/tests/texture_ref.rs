use std::collections::HashSet;

use super::*;
use crate::engine::{TextureAssetType, texture_ref_from_parts, texture_ref_parts};
use crate::{Asset, AssetId, Resource};

struct ImageAsset;

impl Resource for ImageAsset {}
impl Asset for ImageAsset {
    const TYPE_NAME: &'static str = "test.texture_ref.image";
}
impl TextureAssetType for ImageAsset {
    const KIND: TextureKind = TextureKind::Asset;
}

struct TargetAsset;

impl Resource for TargetAsset {}
impl Asset for TargetAsset {
    const TYPE_NAME: &'static str = "test.texture_ref.target";
}
impl TextureAssetType for TargetAsset {
    const KIND: TextureKind = TextureKind::RenderAsset;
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
        (TextureRefParts::Asset(id(1)), TextureKind::Asset),
        (TextureRefParts::RenderAsset(id(2)), TextureKind::RenderAsset),
        (TextureRefParts::Runtime(3), TextureKind::Runtime),
        (TextureRefParts::Render(4), TextureKind::Render),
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
    assert_eq!(texture_ref_parts(image), TextureRefParts::Asset(id(7)));
    assert_eq!(image.kind(), Some(TextureKind::Asset));

    let target = TextureRef::from(AssetRef::<TargetAsset>::new(id(7)));
    assert_eq!(texture_ref_parts(target), TextureRefParts::RenderAsset(id(7)));
    assert_eq!(target.kind(), Some(TextureKind::RenderAsset));
}

#[test]
fn a_nil_asset_reference_gives_the_nil_texture_reference() {
    assert!(TextureRef::from(AssetRef::<ImageAsset>::nil()).is_nil());
    assert!(TextureRef::from(AssetRef::<TargetAsset>::nil()).is_nil());
}

#[test]
fn equality_and_hashing_follow_kind_and_payload() {
    let same_id_asset = texture_ref_from_parts(TextureRefParts::Asset(id(9)));
    let same_id_target = texture_ref_from_parts(TextureRefParts::RenderAsset(id(9)));
    let runtime = texture_ref_from_parts(TextureRefParts::Runtime(9));
    let render = texture_ref_from_parts(TextureRefParts::Render(9));
    assert_eq!(same_id_asset, TextureRef::from(AssetRef::<ImageAsset>::new(id(9))));
    assert_ne!(same_id_asset, same_id_target);
    assert_ne!(runtime, render);
    assert_ne!(runtime, texture_ref_from_parts(TextureRefParts::Runtime(10)));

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
