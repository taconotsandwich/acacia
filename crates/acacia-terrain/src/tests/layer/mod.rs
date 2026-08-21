use super::*;
use acacia_core::AssetId;

#[test]
fn new_applies_spec_defaults() {
    let albedo = Handle::<Texture>::new(AssetId::new());
    let layer = TerrainLayer::new("Grass", albedo.clone(), Vec2::new(8.0, 8.0));
    assert_eq!(layer.name, "Grass");
    assert_eq!(layer.albedo.id(), albedo.id());
    assert_eq!(layer.tiling, Vec2::new(8.0, 8.0));
    assert!(layer.normal.is_none());
    assert!(layer.roughness_map.is_none());
    assert!(layer.height_map.is_none());
    assert_eq!(layer.roughness, 0.5);
    assert_eq!(layer.height_scale, 0.5);
}
