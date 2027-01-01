use super::asset_hydration::record_import_output;
use super::*;
use acacia_core::Asset;
#[cfg(feature = "rendering2d-test-support")]
use acacia_core::Vector2;
#[cfg(feature = "rendering2d-test-support")]
use acacia_render2d::sprite_asset::StoredSprite;
use std::path::Path;

pub fn publish<T: Asset>(root: &Path, id: AssetId, bytes: &[u8]) {
    record_import_output(root, id, bytes, T::TYPE_NAME);
}

#[cfg(feature = "rendering2d-test-support")]
pub fn sprite_bytes(atlas: AssetId, pixels_per_unit: f32) -> Vec<u8> {
    let stored = StoredSprite {
        atlas,
        rect: acacia_core::Rect::from_min_max(Vector2::ZERO, Vector2::ONE),
        trim_rect: None,
        pivot: [0.5, 0.5],
        pixels_per_unit,
        border: None,
        mesh: None,
        physics_shape: None,
        normal_map: None,
        color_space: Default::default(),
        premultiplied: true,
        filter: Default::default(),
        wrap: Default::default(),
    };
    acacia_binary::binary_value::encode(&acacia_binary::to_value(stored).unwrap()).unwrap()
}
