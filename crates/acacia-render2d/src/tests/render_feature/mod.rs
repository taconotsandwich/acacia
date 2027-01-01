use acacia_app::{RenderLayerMask, SortLayer, SortOrder};
use acacia_core::engine::ToScript;
use acacia_core::{AssetId, FilterMode, Matrix4x4, Rect, Vector2, Vector4};
use acacia_ecs::transform2d::WorldTransform2D;
use acacia_ecs::{RenderLayers, World};
use acacia_gpu::{RuntimeRenderTextureRegistry, TextureFormat};
use acacia_loader::Handle;

use crate::camera_selection::{Render2DView, RenderCamera2D};
use crate::camera2d::{Camera2D, PixelsPerUnit, ScreenSize};
use crate::renderer::SpriteRenderer;
use crate::sort::{IsometricSort, YSort};
use crate::sprite_asset::{AtlasSpriteEntry, Sprite, SpriteAlphaEncoding, TextureAtlas};

use super::sprite_batch::{FallbackSpriteEntry, fallback_entry_matches_batch};
use super::*;

mod affine;
mod culling;
mod sort_order;

fn loaded_atlas() -> Handle<TextureAtlas> {
    let atlas = TextureAtlas {
        key: "a".to_string(),
        sprites: vec![AtlasSpriteEntry {
            name: "s".to_string(),
            sprite_id: AssetId::new(),
            rect: Rect::from_min_max(Vector2::ZERO, Vector2::splat(64.0)),
            pivot: Vec2::splat(0.5),
        }],
        sprites_by_name: {
            let mut m = std::collections::HashMap::new();
            m.insert("s".to_string(), 0);
            m
        },
        width: 64,
        height: 64,
        filter_mode: FilterMode::Linear,
        alpha_mode: SpriteAlphaEncoding::Premultiplied,
        // texture / gpu_texture unused by the CPU collect path.
        ..Default::default()
    };
    let h = Handle::<TextureAtlas>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&h);
    acacia_loader::engine::handle_set_loaded(&h, atlas);
    h
}

fn loaded_sprite(atlas: Handle<TextureAtlas>) -> Handle<Sprite> {
    let sprite = crate::engine::sprite_from_atlas(
        atlas,
        Rect::from_min_max(Vector2::ZERO, Vector2::splat(64.0)),
        Vec2::splat(0.5),
        100.0,
    );
    let h = Handle::<Sprite>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&h);
    acacia_loader::engine::handle_set_loaded(&h, sprite);
    h
}

fn make_global(pos: Vec2) -> WorldTransform2D {
    acacia_ecs::engine::world_transform_2d(pos, 0.0, Vec2::ONE)
}

fn world_with_camera(view: (u32, u32)) -> World {
    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.register_component::<SpriteRenderer>("SpriteRenderer");
    world.register_component::<YSort>("YSort");
    world.register_component::<IsometricSort>("IsometricSort");
    world.register_component::<ParallaxOffset>("ParallaxOffset");
    world.register_component::<StubOverride>("StubOverride");
    world.insert_resource(ScreenSize::new(view.0, view.1));
    world.insert_resource(PixelsPerUnit::default());
    let cam = world.spawn();
    world.add_component(cam, Camera2D::default());
    world.add_component(cam, make_global(Vec2::ZERO));
    world
}

#[test]
fn collect_is_empty_without_camera() {
    let mut world = World::new();
    world.register_component::<SpriteRenderer>("SpriteRenderer");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    let frame = collect_sprites(&world);
    assert!(frame.sprites.is_empty());
    assert!(frame.atlases.is_empty());
}

#[test]
fn script_cull_2d_entities_filters_by_frustum_visibility_and_layers() {
    let mut world = world_with_camera((200, 200));
    world.register_component::<RenderLayers>("RenderLayers");

    let atlas = loaded_atlas();
    let sprite = loaded_sprite(atlas);

    let inside = world.spawn();
    world.add_component(inside, crate::engine::sprite_renderer_from_handle(sprite.clone()));
    world.add_component(inside, make_global(Vec2::ZERO));
    world.add_component(inside, RenderLayers(0b0001));

    let outside = world.spawn();
    world.add_component(outside, crate::engine::sprite_renderer_from_handle(sprite.clone()));
    world.add_component(outside, make_global(Vec2::new(50.0, 0.0)));

    let hidden = world.spawn();
    world.add_component(
        hidden,
        crate::engine::sprite_renderer_from_handle(sprite.clone()).with_visible(false),
    );
    world.add_component(hidden, make_global(Vec2::ZERO));

    let other_layer = world.spawn();
    world.add_component(other_layer, crate::engine::sprite_renderer_from_handle(sprite));
    world.add_component(other_layer, make_global(Vec2::ZERO));
    world.add_component(other_layer, RenderLayers(0b0010));

    let vp = crate::view_uniform::build_view_projection(
        &Camera2D::default(),
        Vec2::ZERO,
        &ScreenSize::new(200, 200),
        &Render2DSettings::default(),
    );
    let params = acacia_render::CullingParams::new(Matrix4x4::IDENTITY, vp.to_script())
        .with_culling_mask(RenderLayerMask::new(0b0001));
    let visible = cull_2d_entities(&world, &params);
    assert_eq!(visible, vec![inside]);

    let all_layers = acacia_render::CullingParams::new(Matrix4x4::IDENTITY, vp.to_script());
    let visible_all = cull_2d_entities(&world, &all_layers);
    assert!(visible_all.contains(&inside));
    assert!(visible_all.contains(&other_layer));
    assert!(!visible_all.contains(&outside));
    assert!(!visible_all.contains(&hidden));
}

#[test]
fn lit_batching_splits_same_atlas_by_normal_index() {
    let instance = SpriteInstance {
        affine2_row0: [0.0; 3],
        affine2_row1: [0.0; 3],
        region_uv: [0; 4],
        pivot: [0; 2],
        color: [0; 4],
        flags_atlas: 0,
        fill: [0; 4],
    };
    let entry = FallbackSpriteEntry {
        sort_words: [0, 0, 1, 0],
        atlas_index: 2,
        normal_index: 5,
        filter_mode: FilterMode::Nearest,
        instance,
        previous: instance,
    };

    for (atlas_index, normal_index, filter_mode, lit, expected) in [
        (2, 0, FilterMode::Nearest, false, true),
        (2, 0, FilterMode::Linear, false, false),
        (2, 0, FilterMode::Nearest, true, false),
        (2, 5, FilterMode::Nearest, true, true),
        (2, 5, FilterMode::Linear, true, false),
        (3, 5, FilterMode::Nearest, true, false),
    ] {
        assert_eq!(
            fallback_entry_matches_batch(&entry, atlas_index, normal_index, filter_mode, lit),
            expected
        );
    }
}

#[test]
fn collect_single_sprite_inside_viewport() {
    let mut world = world_with_camera((800, 600));
    let atlas = loaded_atlas();
    let sprite = loaded_sprite(atlas);

    let e = world.spawn();
    world.add_component(e, crate::engine::sprite_renderer_from_handle(sprite));
    world.add_component(e, make_global(Vec2::ZERO));

    let frame = collect_sprites(&world);
    assert_eq!(frame.sprites.len(), 1);
    assert_eq!(frame.atlases.len(), 1);
}

#[test]
fn collect_culls_sprite_off_screen() {
    let mut world = world_with_camera((800, 600));
    let atlas = loaded_atlas();
    let sprite = loaded_sprite(atlas);

    let e = world.spawn();
    world.add_component(e, crate::engine::sprite_renderer_from_handle(sprite));
    world.add_component(e, make_global(Vec2::new(1_000.0, 0.0)));

    let frame = collect_sprites(&world);
    assert_eq!(frame.sprites.len(), 0);
}

#[test]
fn collect_culls_against_the_camera_it_is_given() {
    let mut world = world_with_camera((800, 600));
    let atlas = loaded_atlas();
    let sprite = loaded_sprite(atlas);
    let e = world.spawn();
    world.add_component(e, crate::engine::sprite_renderer_from_handle(sprite));
    world.add_component(e, make_global(Vec2::new(1_000.0, 0.0)));
    let camera = RenderCamera2D {
        entity: world.spawn(),
        camera: Camera2D::default(),
        transform: make_global(Vec2::new(1_000.0, 0.0)),
    };

    let frame = collect_sprites_for_view(&world, Some(&Render2DView::Camera2D(camera)));

    assert_eq!(frame.sprites.len(), 1);
    assert!(collect_sprites(&world).sprites.is_empty());
}

#[test]
fn collect_draws_only_the_layers_in_the_cameras_culling_mask() {
    let mut world = world_with_camera((800, 600));
    world.register_component::<RenderLayers>("RenderLayers");
    let sprite = loaded_sprite(loaded_atlas());
    // No `RenderLayers` puts a sprite on the default layer.
    let default_layer = world.spawn();
    world.add_component(
        default_layer,
        crate::engine::sprite_renderer_from_handle(sprite.clone()),
    );
    world.add_component(default_layer, make_global(Vec2::ZERO));
    let layer_three = world.spawn();
    world.add_component(layer_three, crate::engine::sprite_renderer_from_handle(sprite));
    world.add_component(layer_three, make_global(Vec2::new(1.0, 0.0)));
    world.add_component(layer_three, RenderLayers(1 << 3));

    for (mask, expected) in [
        (u32::MAX, vec![0.0, 1.0]),
        (RenderLayers::DEFAULT.0, vec![0.0]),
        (1 << 3, vec![1.0]),
        (1 << 4, vec![]),
    ] {
        let camera = RenderCamera2D {
            entity: world.spawn(),
            camera: Camera2D {
                culling_mask: mask,
                ..Camera2D::default()
            },
            transform: make_global(Vec2::ZERO),
        };
        let frame = collect_sprites_for_view(&world, Some(&Render2DView::Camera2D(camera)));

        // `affine2_row0[2]` is the translation x, which tells the sprites apart.
        let mut drawn: Vec<f32> = frame
            .sprites
            .iter()
            .map(|sprite| sprite.instance.affine2_row0[2])
            .collect();
        drawn.sort_by(f32::total_cmp);
        assert_eq!(drawn, expected, "mask {mask:#x}");
    }
}

#[test]
fn collect_culls_against_the_cameras_target_texture() {
    let mut world = world_with_camera((800, 600));
    let mut targets = RuntimeRenderTextureRegistry::new();
    let target = targets
        .create(100, 100, TextureFormat::Rgba8UnormSrgb)
        .expect("a render texture");
    world.insert_resource(targets);
    // Inside the 800x600 screen's view, outside the 100x100 target's.
    let e = world.spawn();
    world.add_component(
        e,
        crate::engine::sprite_renderer_from_handle(loaded_sprite(loaded_atlas())),
    );
    world.add_component(e, make_global(Vec2::new(3.0, 0.0)));

    let target_ref = acacia_core::engine::texture_ref_from_parts(
        acacia_core::engine::TextureRefParts::RuntimeRenderTexture(target.value()),
    );
    for (target_texture, expected) in [(acacia_core::TextureRef::nil(), 1), (target_ref, 0)] {
        let camera = RenderCamera2D {
            entity: world.spawn(),
            camera: Camera2D {
                target_texture,
                ..Camera2D::default()
            },
            transform: make_global(Vec2::ZERO),
        };
        let frame = collect_sprites_for_view(&world, Some(&Render2DView::Camera2D(camera)));

        assert_eq!(frame.sprites.len(), expected, "target {target_texture:?}");
    }
}

#[test]
fn collect_invisible_renderer_is_excluded() {
    let mut world = world_with_camera((800, 600));
    let atlas = loaded_atlas();
    let sprite = loaded_sprite(atlas);

    let e = world.spawn();
    world.add_component(
        e,
        crate::engine::sprite_renderer_from_handle(sprite).with_visible(false),
    );
    world.add_component(e, make_global(Vec2::ZERO));

    let frame = collect_sprites(&world);
    assert!(frame.sprites.is_empty());
}

#[test]
fn collect_skips_a_disabled_renderer_or_inactive_entity() {
    let mut world = world_with_camera((800, 600));
    let sprite = loaded_sprite(loaded_atlas());
    let mut spawn = |x: f32| {
        let e = world.spawn();
        world.add_component(e, crate::engine::sprite_renderer_from_handle(sprite.clone()));
        world.add_component(e, make_global(Vec2::new(x, 0.0)));
        e
    };
    spawn(0.0);
    let disabled = spawn(1.0);
    let inactive = spawn(-1.0);
    world.set_component_enabled::<SpriteRenderer>(disabled, false);
    world.set_active(inactive, false);

    // `affine2_row0[2]` is the translation x, which tells the sprites apart.
    let frame = collect_sprites(&world);
    assert_eq!(frame.sprites.len(), 1);
    assert_eq!(frame.sprites[0].instance.affine2_row0[2], 0.0);
}

#[test]
fn collect_sorts_by_layer_and_order() {
    let mut world = world_with_camera((800, 600));
    let atlas = loaded_atlas();
    let sprite = loaded_sprite(atlas);

    // Order: 5 (back), -2 (front by negative), UI layer (last by layer).
    let a = world.spawn();
    world.add_component(
        a,
        crate::engine::sprite_renderer_from_handle(sprite.clone())
            .with_sort_layer(SortLayer::new(0))
            .with_sort_order(SortOrder::new(5)),
    );
    world.add_component(a, make_global(Vec2::ZERO));

    let b = world.spawn();
    world.add_component(
        b,
        crate::engine::sprite_renderer_from_handle(sprite.clone())
            .with_sort_layer(SortLayer::new(0))
            .with_sort_order(SortOrder::new(-2)),
    );
    world.add_component(b, make_global(Vec2::ZERO));

    let c = world.spawn();
    world.add_component(
        c,
        crate::engine::sprite_renderer_from_handle(sprite).with_sort_layer(SortLayer::new(1)),
    );
    world.add_component(c, make_global(Vec2::ZERO));

    let frame = collect_sprites(&world);
    assert_eq!(frame.sprites.len(), 3);
    assert!(frame.sprites[0].sort_key < frame.sprites[1].sort_key);
    assert!(frame.sprites[1].sort_key < frame.sprites[2].sort_key);
}

#[test]
fn collect_applies_ysort_marker() {
    let mut world = world_with_camera((800, 600));
    let atlas = loaded_atlas();
    let sprite = loaded_sprite(atlas);

    let top = world.spawn();
    world.add_component(top, crate::engine::sprite_renderer_from_handle(sprite.clone()));
    world.add_component(top, make_global(Vec2::new(0.0, 1.0)));
    world.add_component(top, YSort);

    let bottom = world.spawn();
    world.add_component(bottom, crate::engine::sprite_renderer_from_handle(sprite));
    world.add_component(bottom, make_global(Vec2::new(0.0, -1.0)));
    world.add_component(bottom, YSort);

    let frame = collect_sprites(&world);
    // Bottom of screen (y = -1) renders in front (later in sort order)
    // because YSort sorts by `-position.y` and a larger depth sorts later.
    assert_eq!(frame.sprites.len(), 2);
    assert!(frame.sprites[0].sort_key < frame.sprites[1].sort_key);
}

/// Stand-in for a downstream package's animation component (the real one is
/// `acacia-animation2d`'s `SpriteAnimator`). Marks the entities whose effective
/// sprite the registered contributor resolves.
#[derive(acacia_ecs::Component)]
#[component(clone = never)]
struct StubOverride;

/// Sprite the stub contributor resolves to, so the `fn`-pointer resolver can
/// reach it without capturing.
struct StubOverrideSprite(Handle<Sprite>);

impl acacia_ecs::Resource for StubOverrideSprite {}

fn stub_effective_sprite(world: &World, entity: Entity) -> Option<Handle<Sprite>> {
    let _override = world.get_component::<StubOverride>(entity)?;
    Some(world.get_resource::<StubOverrideSprite>()?.0.clone())
}

fn register_stub_override(world: &mut World, sprite: Handle<Sprite>) {
    world.insert_resource(StubOverrideSprite(sprite));
    let mut registry = crate::effective_sprite::EffectiveSpriteRegistry::new();
    registry.register(crate::effective_sprite::EffectiveSpriteContributor::new(
        "test::stub",
        acacia_core::ComponentTypeId::of::<StubOverride>(),
        stub_effective_sprite,
    ));
    world.insert_resource(registry);
}

#[test]
fn collect_uses_the_registered_effective_sprite_override() {
    // A registered contributor replaces the authored sprite at collect time
    // without mutating the renderer component. Two distinct atlases make the
    // substitution observable on `frame.sprites[0]` — the collected atlas has
    // to be the override's, not the authored one.
    let mut world = world_with_camera((800, 600));
    let authored_atlas = loaded_atlas();
    let override_atlas = loaded_atlas();
    let authored_atlas_id = authored_atlas.id();
    let override_atlas_id = override_atlas.id();
    assert_ne!(authored_atlas_id, override_atlas_id);

    let authored = loaded_sprite(authored_atlas);
    let overridden = loaded_sprite(override_atlas);
    register_stub_override(&mut world, overridden);

    let e = world.spawn();
    world.add_component(e, crate::engine::sprite_renderer_from_handle(authored.clone()));
    world.add_component(e, make_global(Vec2::ZERO));
    world.add_component(e, StubOverride);

    let frame = collect_sprites(&world);
    assert_eq!(frame.sprites.len(), 1);
    assert_eq!(
        frame.sprites[0].atlas_asset, override_atlas_id,
        "collected sprite must use the override's atlas, not the authored one"
    );
    assert!(
        frame.atlases.contains(&override_atlas_id),
        "atlas list must include the override's atlas"
    );
    assert!(
        !frame.atlases.contains(&authored_atlas_id),
        "atlas list must not include the authored atlas (the override replaced it)"
    );
    // The renderer's authored sprite is preserved.
    let renderer = world.get_component::<SpriteRenderer>(e).unwrap();
    assert_eq!(renderer.sprite.id(), authored.id());
}

#[test]
fn collect_falls_back_to_the_authored_sprite_without_the_marker() {
    // Entities the contributor does not mark keep the authored sprite, so a
    // package registering an override never disturbs plain sprites.
    let mut world = world_with_camera((800, 600));
    let authored_atlas = loaded_atlas();
    let authored_atlas_id = authored_atlas.id();
    let authored = loaded_sprite(authored_atlas);
    register_stub_override(&mut world, loaded_sprite(loaded_atlas()));

    let e = world.spawn();
    world.add_component(e, crate::engine::sprite_renderer_from_handle(authored));
    world.add_component(e, make_global(Vec2::ZERO));

    let frame = collect_sprites(&world);
    assert_eq!(frame.sprites.len(), 1);
    assert_eq!(frame.sprites[0].atlas_asset, authored_atlas_id);
}

#[test]
fn collect_atlas_list_is_sorted_by_asset_id() {
    // The module's determinism contract is that `atlas_index` ↔ `AssetId`
    // mapping is the same across runs given the same atlas set. Spawn
    // four distinct atlases; `AssetId::new` generates random UUIDs so
    // first-encounter spawn order almost certainly differs from sorted
    // order. The collected `frame.atlases` must be sorted ascending.
    let mut world = world_with_camera((800, 600));
    let atlases = [loaded_atlas(), loaded_atlas(), loaded_atlas(), loaded_atlas()];
    for (i, atlas) in atlases.iter().enumerate() {
        let sprite = loaded_sprite(atlas.clone());
        let e = world.spawn();
        world.add_component(e, crate::engine::sprite_renderer_from_handle(sprite));
        world.add_component(e, make_global(Vec2::new(i as f32 * 0.1, 0.0)));
    }

    let frame = collect_sprites(&world);
    assert_eq!(frame.atlases.len(), 4);
    for w in frame.atlases.windows(2) {
        assert!(
            w[0].value() < w[1].value(),
            "atlas list must be sorted ascending by AssetId; got {:?}",
            frame.atlases
        );
    }
}

#[test]
fn collect_breaks_sort_key_ties_by_entity() {
    // Sprites with identical (layer, translucency, order, atlas_index)
    // produce identical sort_keys. The collect step tie-breaks by source
    // entity so the relative order of tied sprites is deterministic
    // regardless of how `sort_unstable_by_key` would have arranged ties.
    let mut world = world_with_camera((800, 600));
    let atlas = loaded_atlas();
    let sprite = loaded_sprite(atlas);

    let a = world.spawn();
    world.add_component(a, crate::engine::sprite_renderer_from_handle(sprite.clone()));
    world.add_component(a, make_global(Vec2::new(-1.0, 0.0)));

    let b = world.spawn();
    world.add_component(b, crate::engine::sprite_renderer_from_handle(sprite));
    world.add_component(b, make_global(Vec2::new(1.0, 0.0)));

    let frame = collect_sprites(&world);
    assert_eq!(frame.sprites.len(), 2);
    assert_eq!(
        frame.sprites[0].sort_key, frame.sprites[1].sort_key,
        "test setup invariant: sort_keys must tie for this test to exercise the tie-breaker"
    );
    // `a` was spawned first → lower entity index → sorts before `b`.
    // `affine2_row0[2]` is the translation x in the 2×3 affine; entity
    // `a` is at x=-1, entity `b` at x=+1.
    assert_eq!(
        frame.sprites[0].instance.affine2_row0[2], -1.0,
        "first sprite should be the first-spawned entity (a, at x=-1.0)"
    );
    assert_eq!(
        frame.sprites[1].instance.affine2_row0[2], 1.0,
        "second sprite should be the second-spawned entity (b, at x=+1.0)"
    );
}

#[test]
fn collect_and_cull_respect_sliced_tiled_sizes_and_filter_override() {
    use crate::renderer::SpriteDrawMode;

    let mut world = world_with_camera((400, 400));
    let atlas = loaded_atlas(); // Linear atlas
    let mut inner = crate::engine::sprite_from_atlas(
        atlas,
        Rect::from_min_max(Vector2::ZERO, Vector2::splat(64.0)),
        Vec2::splat(0.5),
        100.0,
    );
    inner.border = Some(Vector4::new(16.0, 16.0, 16.0, 16.0));
    let sprite = loaded(AssetId::new(), inner);

    let sliced = world.spawn();
    world.add_component(
        sliced,
        crate::engine::sprite_renderer_from_handle(sprite.clone())
            .with_draw_mode(SpriteDrawMode::Sliced)
            .with_size(Vector2::new(2.0, 1.5))
            .unwrap()
            .with_filter_mode(Some(FilterMode::Nearest)),
    );
    world.add_component(sliced, make_global(Vec2::ZERO));

    let zero_sized = world.spawn();
    world.add_component(
        zero_sized,
        crate::engine::sprite_renderer_from_handle(sprite)
            .with_draw_mode(SpriteDrawMode::Tiled)
            .with_size(Vector2::ZERO)
            .unwrap(),
    );
    world.add_component(zero_sized, make_global(Vec2::ZERO));

    let frame = collect_sprites(&world);
    assert_eq!(frame.sprites.len(), 9);
    assert!(frame.sprites.iter().all(|s| s.entity == sliced));
    assert!(frame.sprites.iter().all(|s| s.atlas_filter_mode == FilterMode::Nearest));

    let vp = crate::view_uniform::build_view_projection(
        &Camera2D::default(),
        Vec2::ZERO,
        &ScreenSize::new(400, 400),
        &Render2DSettings::default(),
    );
    let params = acacia_render::CullingParams::new(Matrix4x4::IDENTITY, vp.to_script());
    let visible = cull_2d_entities(&world, &params);
    assert_eq!(visible, vec![sliced]);
}

#[test]
fn collect_sprites_packs_effective_sort_layer_for_simple_sliced_tiled_and_sorting_group() {
    use crate::instance::unpack_sort_layer;
    use crate::renderer::SpriteDrawMode;
    use crate::sorting_group::SortingGroup;
    use acacia_ecs::{Children, Parent};

    let mut world = world_with_camera((400, 400));
    world.register_component::<SortingGroup>("SortingGroup");
    world.register_component::<Parent>("Parent");
    world.register_component::<Children>("Children");
    let atlas = loaded_atlas();
    let mut inner = crate::engine::sprite_from_atlas(
        atlas,
        Rect::from_min_max(Vector2::ZERO, Vector2::splat(64.0)),
        Vec2::splat(0.5),
        100.0,
    );
    inner.border = Some(Vector4::new(16.0, 16.0, 16.0, 16.0));
    let sprite = loaded(AssetId::new(), inner);

    let simple = world.spawn();
    world.add_component(
        simple,
        crate::engine::sprite_renderer_from_handle(sprite.clone()).with_sort_layer(SortLayer::new(3)),
    );
    world.add_component(simple, make_global(Vec2::ZERO));

    let group = world.spawn();
    world.add_component(group, SortingGroup::new().with_sort_layer(SortLayer::new(5)));
    world.add_component(group, make_global(Vec2::ZERO));
    let grouped_child = world.spawn();
    world.add_component(
        grouped_child,
        crate::engine::sprite_renderer_from_handle(sprite.clone()).with_sort_layer(SortLayer::new(1)),
    );
    world.add_component(grouped_child, make_global(Vec2::ZERO));
    world.add_component(grouped_child, Parent(group));
    world.add_component(group, Children(vec![grouped_child].into()));

    let sliced = world.spawn();
    world.add_component(
        sliced,
        crate::engine::sprite_renderer_from_handle(sprite.clone())
            .with_draw_mode(SpriteDrawMode::Sliced)
            .with_size(Vector2::new(2.0, 1.5))
            .unwrap()
            .with_sort_layer(SortLayer::new(7)),
    );
    world.add_component(sliced, make_global(Vec2::ZERO));

    let tiled = world.spawn();
    world.add_component(
        tiled,
        crate::engine::sprite_renderer_from_handle(sprite)
            .with_draw_mode(SpriteDrawMode::Tiled)
            .with_size(Vector2::new(1.5, 1.5))
            .unwrap()
            .with_sort_layer(SortLayer::new(9)),
    );
    world.add_component(tiled, make_global(Vec2::ZERO));

    let frame = collect_sprites(&world);
    let layers_for = |entity: Entity| -> Vec<u8> {
        frame
            .sprites
            .iter()
            .filter(|s| s.entity == entity)
            .map(|s| unpack_sort_layer(s.instance.flags_atlas))
            .collect()
    };

    assert_eq!(layers_for(simple), vec![3]);
    assert_eq!(layers_for(grouped_child), vec![5]);
    let sliced_layers = layers_for(sliced);
    assert_eq!(sliced_layers.len(), 9);
    assert!(sliced_layers.iter().all(|&layer| layer == 7));
    let tiled_layers = layers_for(tiled);
    assert!(!tiled_layers.is_empty());
    assert!(tiled_layers.iter().all(|&layer| layer == 9));
}

fn loaded<T: acacia_core::Asset>(id: AssetId, value: T) -> Handle<T> {
    let h = Handle::new(id);
    acacia_loader::engine::handle_set_loading(&h);
    acacia_loader::engine::handle_set_loaded(&h, value);
    h
}

mod motion;
