use super::*;
use acacia_app::{SortLayer, SortOrder};
use acacia_core::{AssetId, Color};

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
    let r = SpriteRenderer::new(dummy_sprite()).with_pivot(PivotMode::Override(Vec2::new(0.25, 0.75)));
    assert_eq!(r.pivot_mode(), PivotMode::Override(Vec2::new(0.25, 0.75)));
    assert!(!r.flags.get(FLAG_USE_ASSET_PIVOT));
}

#[test]
fn pivot_mode_asset_round_trip() {
    let r = SpriteRenderer::new(dummy_sprite())
        .with_pivot(PivotMode::Override(Vec2::new(0.25, 0.75)))
        .with_pivot(PivotMode::Asset);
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
