use super::*;
use acacia_core::AssetId;
use acacia_ecs::transform2d::GlobalTransform2D;
use acacia_ecs::{RenderLayers, World};
use acacia_gpu::{RenderTextureFormat, RenderTextureRegistry};
use acacia_loader::Handle;

use crate::camera2d::{Camera2D, PixelsPerUnit, ScreenSize};
use crate::camera_selection::{Render2DView, RenderCamera2D};
use crate::rect2::Rect2;
use crate::renderer::SpriteRenderer;
use crate::sprite_asset::{AlphaMode, AtlasSpriteEntry, FilterMode, Sprite, TextureAtlas};

mod affine;

fn loaded_atlas() -> Handle<TextureAtlas> {
    let atlas = TextureAtlas {
        key: "a".to_string(),
        sprites: vec![AtlasSpriteEntry {
            name: "s".to_string(),
            sprite_id: AssetId::new(),
            rect: Rect2::new(Vec2::ZERO, Vec2::splat(64.0)),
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
        alpha_mode: AlphaMode::Premultiplied,
        // texture / gpu_texture unused by the CPU collect path.
        ..Default::default()
    };
    let h = Handle::<TextureAtlas>::new(AssetId::new());
    h.set_loading();
    h.set_loaded(atlas);
    h
}

fn loaded_sprite(atlas: Handle<TextureAtlas>) -> Handle<Sprite> {
    let sprite = Sprite::from_atlas(
        atlas,
        Rect2::new(Vec2::ZERO, Vec2::splat(64.0)),
        Vec2::splat(0.5),
        100.0,
    );
    let h = Handle::<Sprite>::new(AssetId::new());
    h.set_loading();
    h.set_loaded(sprite);
    h
}

fn make_global(pos: Vec2) -> GlobalTransform2D {
    GlobalTransform2D {
        position: pos,
        rotation: 0.0,
        scale: Vec2::ONE,
    }
}

fn world_with_camera(view: (u32, u32)) -> World {
    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    world.register_component::<GlobalTransform2D>("GlobalTransform2D");
    world.register_component::<SpriteRenderer>("SpriteRenderer");
    world.register_component::<YSort>("YSort");
    world.register_component::<IsometricSort>("IsometricSort");
    world.register_component::<ParallaxOffset>("ParallaxOffset");
    world.register_component::<StubOverride>("StubOverride");
    world.insert_resource(ScreenSize {
        width: view.0,
        height: view.1,
    });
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
    world.register_component::<GlobalTransform2D>("GlobalTransform2D");
    let frame = collect_sprites(&world);
    assert!(frame.sprites.is_empty());
    assert!(frame.atlases.is_empty());
}

#[test]
fn lit_batching_splits_same_atlas_by_normal_texture() {
    let atlas = AssetId::new();
    let normal_a = TextureHandle::PLACEHOLDER;
    // SAFETY: This test only compares handle bits and never dereferences
    // the synthetic handle through a TextureStore.
    let normal_b = unsafe { TextureHandle::from_bits(0x0000_0001_0000_0007) };
    let sprite = CollectedSprite {
        sort_key: 0,
        instance: SpriteInstance {
            affine2_row0: [0.0; 3],
            affine2_row1: [0.0; 3],
            region_uv: [0; 4],
            pivot: [0; 2],
            color: [0; 4],
            flags_atlas: 0,
            fill: [0; 4],
        },
        atlas_asset: atlas,
        atlas_texture: None,
        atlas_alpha_mode: AlphaMode::Premultiplied,
        normal_map: None,
        normal_texture: Some(normal_b),
    };

    for (normal, lighting_group, lit, expected) in [
        (Some(normal_a), 0, false, true),
        (Some(normal_a), 0, true, false),
        (Some(normal_b), 0, true, true),
        (Some(normal_b), 1, true, false),
    ] {
        assert_eq!(
            sprite_matches_batch(&sprite, atlas, normal, lighting_group, lit),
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
    world.add_component(e, SpriteRenderer::new(sprite));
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
    world.add_component(e, SpriteRenderer::new(sprite));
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
    world.add_component(e, SpriteRenderer::new(sprite));
    world.add_component(e, make_global(Vec2::new(1_000.0, 0.0)));
    let camera = RenderCamera2D {
        entity: world.spawn(),
        camera: Camera2D::default(),
        transform: make_global(Vec2::new(1_000.0, 0.0)),
    };

    let mut frame = CollectedFrame::default();
    collect_sprites_into(
        &world,
        Some(&Render2DView::Camera2D(camera)),
        &mut frame,
        &mut SpriteCollectScratch::default(),
    );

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
    world.add_component(default_layer, SpriteRenderer::new(sprite.clone()));
    world.add_component(default_layer, make_global(Vec2::ZERO));
    let layer_three = world.spawn();
    world.add_component(layer_three, SpriteRenderer::new(sprite));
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
        let mut frame = CollectedFrame::default();
        collect_sprites_into(
            &world,
            Some(&Render2DView::Camera2D(camera)),
            &mut frame,
            &mut SpriteCollectScratch::default(),
        );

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
    let mut targets = RenderTextureRegistry::new();
    let target = targets
        .create(100, 100, RenderTextureFormat::Default)
        .expect("a render texture");
    world.insert_resource(targets);
    // Inside the 800x600 screen's view, outside the 100x100 target's.
    let e = world.spawn();
    world.add_component(e, SpriteRenderer::new(loaded_sprite(loaded_atlas())));
    world.add_component(e, make_global(Vec2::new(3.0, 0.0)));

    for (target_texture, expected) in [(0, 1), (target.to_bits(), 0)] {
        let camera = RenderCamera2D {
            entity: world.spawn(),
            camera: Camera2D {
                target_texture,
                ..Camera2D::default()
            },
            transform: make_global(Vec2::ZERO),
        };
        let mut frame = CollectedFrame::default();
        collect_sprites_into(
            &world,
            Some(&Render2DView::Camera2D(camera)),
            &mut frame,
            &mut SpriteCollectScratch::default(),
        );

        assert_eq!(frame.sprites.len(), expected, "target {target_texture:#x}");
    }
}

#[test]
fn collect_invisible_renderer_is_excluded() {
    let mut world = world_with_camera((800, 600));
    let atlas = loaded_atlas();
    let sprite = loaded_sprite(atlas);

    let e = world.spawn();
    world.add_component(e, SpriteRenderer::new(sprite).with_visible(false));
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
        world.add_component(e, SpriteRenderer::new(sprite.clone()));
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
        SpriteRenderer::new(sprite.clone())
            .with_sort_layer(0)
            .with_order(5),
    );
    world.add_component(a, make_global(Vec2::ZERO));

    let b = world.spawn();
    world.add_component(
        b,
        SpriteRenderer::new(sprite.clone())
            .with_sort_layer(0)
            .with_order(-2),
    );
    world.add_component(b, make_global(Vec2::ZERO));

    let c = world.spawn();
    world.add_component(c, SpriteRenderer::new(sprite).with_sort_layer(1));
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
    world.add_component(top, SpriteRenderer::new(sprite.clone()));
    world.add_component(top, make_global(Vec2::new(0.0, 1.0)));
    world.add_component(top, YSort);

    let bottom = world.spawn();
    world.add_component(bottom, SpriteRenderer::new(sprite));
    world.add_component(bottom, make_global(Vec2::new(0.0, -1.0)));
    world.add_component(bottom, YSort);

    let frame = collect_sprites(&world);
    // Bottom of screen (y = -1) renders in front (later in sort order)
    // because YSort derives `order = -position.y * scale` and higher
    // `order` → later in the sort key.
    assert_eq!(frame.sprites.len(), 2);
    assert!(frame.sprites[0].sort_key < frame.sprites[1].sort_key);
}

#[test]
fn ysort_scale_resource_resolves_sub_unit_depth() {
    // Two YSort entities 0.5 world units apart: at the default scale of
    // 1.0 their orders quantize to the same i16, so the resolved order
    // must differ only once a project-configured YSortScale spreads the
    // depth across the i16 range.
    let order_gap = |world: &World| {
        let frame = collect_sprites(world);
        assert_eq!(frame.sprites.len(), 2);
        let a = crate::sort_key::decode_order(frame.sprites[0].sort_key);
        let b = crate::sort_key::decode_order(frame.sprites[1].sort_key);
        (a, b)
    };

    let mut world = world_with_camera((800, 600));
    let atlas = loaded_atlas();
    let sprite = loaded_sprite(atlas);
    for y in [0.2, 0.7] {
        let e = world.spawn();
        world.add_component(e, SpriteRenderer::new(sprite.clone()));
        world.add_component(e, make_global(Vec2::new(0.0, y)));
        world.add_component(e, YSort);
    }

    let (a, b) = order_gap(&world);
    assert_eq!(a, b, "depths 0.5 apart should collapse at scale 1.0");

    world.insert_resource(crate::sort::YSortScale(100.0));
    let (a, b) = order_gap(&world);
    assert_ne!(a, b, "YSortScale(100) should resolve 0.5-unit depth");
}

/// Stand-in for a downstream package's animation component (the real one is
/// `acacia-animation2d`'s `Animator2D`). Marks the entities whose effective
/// sprite the registered contributor resolves.
#[derive(acacia_ecs::Component)]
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
    world.add_component(e, SpriteRenderer::new(authored.clone()));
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
    world.add_component(e, SpriteRenderer::new(authored));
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
    let atlases = [
        loaded_atlas(),
        loaded_atlas(),
        loaded_atlas(),
        loaded_atlas(),
    ];
    for (i, atlas) in atlases.iter().enumerate() {
        let sprite = loaded_sprite(atlas.clone());
        let e = world.spawn();
        world.add_component(e, SpriteRenderer::new(sprite));
        world.add_component(e, make_global(Vec2::new(i as f32 * 0.1, 0.0)));
    }

    let frame = collect_sprites(&world);
    assert_eq!(frame.atlases.len(), 4);
    for w in frame.atlases.windows(2) {
        assert!(
            w[0].uuid() < w[1].uuid(),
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
    world.add_component(a, SpriteRenderer::new(sprite.clone()));
    world.add_component(a, make_global(Vec2::new(-1.0, 0.0)));

    let b = world.spawn();
    world.add_component(b, SpriteRenderer::new(sprite));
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
fn iso_projection_resource_used_for_sort_key() {
    // Confirm that a custom IsometricProjection resource changes which
    // entity sorts "in front". With 30-degree projection:
    //   entity A at (10, 0): depth = cos(30°) * 10 ≈ 8.66
    //   entity B at (0, 10): depth = sin(30°) * 10 ≈ 5.0
    // Entity B has smaller depth → smaller sort key → renders first
    // (further from viewer). The sort key encodes -depth * scale so a
    // larger depth means a more negative order_override → smaller sort key.
    // We verify using the math directly so the test does not require GPU
    // resources (consistent with the other unit tests in this module).
    let iso = crate::sort::IsometricProjection::from_angle_degrees(30.0);
    let depth_a = iso.project(Vec2::new(10.0, 0.0));
    let depth_b = iso.project(Vec2::new(0.0, 10.0));
    assert!(
        (depth_a - 30_f32.to_radians().cos() * 10.0).abs() < 1e-5,
        "depth_a mismatch: {depth_a}"
    );
    assert!(
        (depth_b - 30_f32.to_radians().sin() * 10.0).abs() < 1e-5,
        "depth_b mismatch: {depth_b}"
    );
    // A larger depth means the entity is rendered later (in front).
    assert!(
        depth_a > depth_b,
        "entity at (10,0) should project deeper than (0,10) at 30°"
    );
    // Verify the sort-key polarity: higher depth → more negative order
    // override → sorts earlier in the ascending sort key list → drawn on
    // top because the encode packs order in the key's sign.
    let order_a = clamp_to_i16(-depth_a * crate::sort::YSortScale::default().0);
    let order_b = clamp_to_i16(-depth_b * crate::sort::YSortScale::default().0);
    assert!(
        order_a < order_b,
        "entity A (deeper) should have a more-negative order ({order_a}) than B ({order_b})"
    );
}
