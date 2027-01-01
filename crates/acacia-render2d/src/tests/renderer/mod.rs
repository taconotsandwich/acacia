use super::*;
use acacia_app::{SortLayer, SortOrder};
use acacia_core::engine::ToScript;
use acacia_core::{AssetId, Color};
use glam::Vec2;

fn dummy_sprite() -> Handle<Sprite> {
    Handle::<Sprite>::new(AssetId::new())
}

#[test]
fn new_defaults_are_visible_with_asset_pivot_and_white_tint() {
    let r = SpriteRenderer::new(dummy_sprite());
    assert!(r.is_visible());
    assert!(!r.flip_x());
    assert!(!r.flip_y());
    assert_eq!(r.pivot_mode(), PivotMode::Asset);
    assert_eq!(r.color, Color::WHITE);
    assert_eq!(r.sort_layer, SortLayer::new(0));
    assert_eq!(r.sort_order, SortOrder::new(0));
    assert_eq!(r.draw_mode(), SpriteDrawMode::Simple);
    assert_eq!(r.size(), Vector2::ONE);
    assert_eq!(r.filter_mode(), SpriteFilterMode::Atlas);
    assert!(r.material().is_none());
}

#[test]
fn material_builder_and_setter_round_trip() {
    let mat_id = AssetId::new();
    let mut r = SpriteRenderer::new(dummy_sprite()).with_material(Some(Handle::new(mat_id)));
    assert_eq!(r.material().map(Handle::id), Some(mat_id));
    r.set_material(None);
    assert!(r.material().is_none());
}

#[test]
fn draw_mode_size_and_filter_mode_builders_and_validation() {
    let mut r = SpriteRenderer::new(dummy_sprite())
        .with_draw_mode(SpriteDrawMode::Sliced)
        .with_size(Vector2::new(4.5, 2.25))
        .expect("valid positive size")
        .with_filter_mode(SpriteFilterMode::Nearest);
    assert_eq!(r.draw_mode(), SpriteDrawMode::Sliced);
    assert_eq!(r.size(), Vector2::new(4.5, 2.25));
    assert_eq!(r.filter_mode(), SpriteFilterMode::Nearest);

    r.set_draw_mode(SpriteDrawMode::Tiled);
    r.set_filter_mode(SpriteFilterMode::Linear);
    r.set_size(Vector2::ZERO).expect("zero size is valid");
    assert_eq!(r.draw_mode(), SpriteDrawMode::Tiled);
    assert_eq!(r.size(), Vector2::ZERO);
    assert_eq!(r.filter_mode(), SpriteFilterMode::Linear);

    for invalid in [
        Vec2::new(-0.1, 1.0),
        Vec2::new(1.0, -0.1),
        Vec2::new(f32::NAN, 1.0),
        Vec2::new(1.0, f32::NAN),
        Vec2::new(f32::INFINITY, 1.0),
        Vec2::new(1.0, f32::NEG_INFINITY),
    ] {
        assert_eq!(r.set_size(invalid.to_script()), Err(SpriteRendererError::InvalidSize));
        assert_eq!(
            SpriteRenderer::new(dummy_sprite())
                .with_size(invalid.to_script())
                .unwrap_err(),
            SpriteRendererError::InvalidSize
        );
    }
    assert_eq!(r.size(), Vector2::ZERO);

    assert_eq!(SpriteDrawMode::Simple.as_str(), "Simple");
    assert_eq!(SpriteDrawMode::Sliced.as_str(), "Sliced");
    assert_eq!(SpriteDrawMode::Tiled.as_str(), "Tiled");
    assert_eq!(SpriteDrawMode::from_name("Simple"), Some(SpriteDrawMode::Simple));
    assert_eq!(SpriteDrawMode::from_name("Sliced"), Some(SpriteDrawMode::Sliced));
    assert_eq!(SpriteDrawMode::from_name("Tiled"), Some(SpriteDrawMode::Tiled));
    assert_eq!(SpriteDrawMode::from_name("Other"), None);

    assert_eq!(SpriteFilterMode::Atlas.as_str(), "Atlas");
    assert_eq!(SpriteFilterMode::Nearest.as_str(), "Nearest");
    assert_eq!(SpriteFilterMode::Linear.as_str(), "Linear");
    assert_eq!(SpriteFilterMode::from_name("Atlas"), Some(SpriteFilterMode::Atlas));
    assert_eq!(SpriteFilterMode::from_name("Nearest"), Some(SpriteFilterMode::Nearest));
    assert_eq!(SpriteFilterMode::from_name("Linear"), Some(SpriteFilterMode::Linear));
    assert_eq!(SpriteFilterMode::from_name("Other"), None);
}

#[test]
fn builder_sets_flags_and_state() {
    let r = SpriteRenderer::new(dummy_sprite())
        .with_color(Color::new(0.5, 0.5, 1.0, 0.8))
        .with_flip(true, true)
        .with_visible(false)
        .with_sort_layer(SortLayer::new(2))
        .with_sort_order(SortOrder::new(-3));
    assert!(!r.is_visible());
    assert!(r.flip_x());
    assert!(r.flip_y());
    assert_eq!(r.color, Color::new(0.5, 0.5, 1.0, 0.8));
    assert_eq!(r.sort_layer, SortLayer::new(2));
    assert_eq!(r.sort_order, SortOrder::new(-3));
}

#[test]
fn pivot_mode_override_round_trip() {
    let r = SpriteRenderer::new(dummy_sprite()).with_pivot_mode(PivotMode::Override(Vector2::new(0.25, 0.75)));
    assert_eq!(r.pivot_mode(), PivotMode::Override(Vector2::new(0.25, 0.75)));
    assert!(!r.flags.get(FLAG_USE_ASSET_PIVOT));
}

#[test]
fn pivot_mode_asset_round_trip() {
    let r = SpriteRenderer::new(dummy_sprite())
        .with_pivot_mode(PivotMode::Override(Vector2::new(0.25, 0.75)))
        .with_pivot_mode(PivotMode::Asset);
    assert_eq!(r.pivot_mode(), PivotMode::Asset);
    assert!(r.flags.get(FLAG_USE_ASSET_PIVOT));
}

#[test]
fn flags_set_and_get() {
    let mut f = SpriteRendererFlags::DEFAULT;
    assert!(f.get(FLAG_VISIBLE));
    f.set(FLAG_VISIBLE, false);
    assert!(!f.get(FLAG_VISIBLE));
    f.set(FLAG_FLIP_X, true);
    assert!(f.get(FLAG_FLIP_X));
    assert!(!f.get(FLAG_FLIP_Y));
}
