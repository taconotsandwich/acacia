//! End-to-end: `AnimationPlugin2D`'s effective-sprite override drives what
//! `acacia-render2d`'s collect step actually draws.
//!
//! These live here rather than in `acacia-render2d` because the animator is
//! the *consumer* of the sprite asset layer — render2d pins the contributor
//! seam itself with a stub in `render_feature::tests`.

use acacia_animation_core::PlaybackDirection;
use acacia_animation2d::{AnimationPlugin2D, SpriteAnimationClip, engine};
use acacia_app::App;
use acacia_core::{AssetId, FilterMode, Rect, Vector2};
use acacia_ecs::transform2d::WorldTransform2D;
use acacia_loader::Handle;
use acacia_render2d::sprite_asset::{AtlasSpriteEntry, Sprite, SpriteAlphaEncoding, TextureAtlas};
use acacia_render2d::{Camera2D, ScreenSize, SpritePlugin, SpriteRenderer, collect_sprites};
use glam::Vec2;

fn loaded_atlas() -> Handle<TextureAtlas> {
    let atlas = acacia_render2d::engine::texture_atlas_from_data(acacia_render2d::engine::TextureAtlasData {
        key: "a".to_string(),
        sprites: vec![AtlasSpriteEntry {
            name: "s".to_string(),
            sprite_id: AssetId::new(),
            rect: Rect::from_min_max(Vector2::ZERO, Vector2::splat(64.0)),
            pivot: Vec2::splat(0.5),
        }],
        sprites_by_name: {
            let mut names = std::collections::HashMap::new();
            names.insert("s".to_string(), 0);
            names
        },
        width: 64,
        height: 64,
        filter_mode: FilterMode::Linear,
        alpha_mode: SpriteAlphaEncoding::Premultiplied,
        ..Default::default()
    });
    let handle = Handle::<TextureAtlas>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, atlas);
    handle
}

fn loaded_sprite(atlas: Handle<TextureAtlas>) -> Handle<Sprite> {
    let sprite = acacia_render2d::engine::sprite_from_atlas(
        atlas,
        Rect::from_min_max(Vector2::ZERO, Vector2::splat(64.0)),
        Vec2::splat(0.5),
        100.0,
    );
    let handle = Handle::<Sprite>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, sprite);
    handle
}

fn make_global(position: Vec2) -> WorldTransform2D {
    acacia_ecs::engine::world_transform_2d(position, 0.0, Vec2::ONE)
}

fn one_frame_clip(frame: Handle<Sprite>) -> Handle<SpriteAnimationClip> {
    let handle = Handle::<SpriteAnimationClip>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(
        &handle,
        engine::clip_new(vec![frame], vec![0.0, 1.0], 0, PlaybackDirection::Forward),
    );
    handle
}

fn app_with_camera() -> App {
    let mut app = App::new();
    app.add_plugin(SpritePlugin);
    app.add_plugin(AnimationPlugin2D);
    app.world.insert_resource(ScreenSize::new(800, 600));
    let camera = app.world.spawn();
    app.world.add_component(camera, Camera2D::default());
    app.world.add_component(camera, make_global(Vec2::ZERO));
    app
}

#[test]
fn collect_clones_animator_resolved_sprite() {
    // The animator's `current_sprite` overrides the renderer's authored
    // sprite at collect time without mutating the component.
    let mut app = app_with_camera();
    let atlas = loaded_atlas();
    let authored = loaded_sprite(atlas.clone());
    let animated = loaded_sprite(atlas);

    let entity = app.world.spawn();
    app.world.add_component(
        entity,
        acacia_render2d::engine::sprite_renderer_from_handle(authored.clone()),
    );
    app.world.add_component(entity, make_global(Vec2::ZERO));
    app.world
        .add_component(entity, engine::animator_new(one_frame_clip(animated)));

    let frame = collect_sprites(&app.world);
    assert_eq!(frame.sprites.len(), 1);
    // The renderer's authored sprite is preserved.
    let renderer = app.world.get_component::<SpriteRenderer>(entity).unwrap();
    assert_eq!(renderer.sprite().id(), authored.id());
}

#[test]
fn collect_uses_animator_override_for_collected_atlas() {
    // Regression: the build path used to re-read `renderer.sprite` after
    // resolving the animator override at collect time, dropping the
    // override and emitting the authored sprite's atlas. With two
    // distinct atlases the bug is observable on `frame.sprites[0]`.
    let mut app = app_with_camera();
    let authored_atlas = loaded_atlas();
    let animated_atlas = loaded_atlas();
    let authored_atlas_id = authored_atlas.id();
    let animated_atlas_id = animated_atlas.id();
    assert_ne!(authored_atlas_id, animated_atlas_id);

    let authored = loaded_sprite(authored_atlas);
    let animated = loaded_sprite(animated_atlas);

    let entity = app.world.spawn();
    app.world
        .add_component(entity, acacia_render2d::engine::sprite_renderer_from_handle(authored));
    app.world.add_component(entity, make_global(Vec2::ZERO));
    app.world
        .add_component(entity, engine::animator_new(one_frame_clip(animated)));

    let frame = collect_sprites(&app.world);
    assert_eq!(frame.sprites.len(), 1);
    assert_eq!(
        frame.sprites[0].atlas_asset, animated_atlas_id,
        "collected sprite must use the animator's atlas, not the authored one"
    );
    assert!(
        frame.atlases.contains(&animated_atlas_id),
        "atlas list must include the animator's atlas"
    );
    assert!(
        !frame.atlases.contains(&authored_atlas_id),
        "atlas list must not include the authored atlas (animator overrode it)"
    );
}
