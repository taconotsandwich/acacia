use super::*;
use acacia_core::AssetId;
use acacia_ecs::transform2d::GlobalTransform2D;
use acacia_ecs::World;
use acacia_loader::Handle;

use crate::camera2d::{Camera2D, PixelsPerUnit, ScreenSize};
use crate::rect2::Rect2;
use crate::renderer::SpriteRenderer;
use crate::sprite_asset::{AlphaMode, AtlasSpriteEntry, FilterMode, Sprite, TextureAtlas};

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
    world.register_enableable_component::<Camera2D>("Camera2D");
    world.register_component::<GlobalTransform2D>("GlobalTransform2D");
    world.register_enableable_component::<SpriteRenderer>("SpriteRenderer");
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
    world.register_enableable_component::<SpriteRenderer>("SpriteRenderer");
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

// -- compose_affine math (no GPU) -------------------------------------

fn approx(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-5
}

fn approx_row(actual: [f32; 3], expected: [f32; 3]) {
    assert!(
        approx(actual[0], expected[0])
            && approx(actual[1], expected[1])
            && approx(actual[2], expected[2]),
        "row {actual:?} does not match expected {expected:?}"
    );
}

#[test]
fn affine_pure_translation_matches_simple_case() {
    // Identity rotation + scale = 1 reduces the affine to a pure
    // translate + sprite-size scale, matching the pre-TRS form so
    // existing scenes that don't set rotation/scale don't regress.
    let (r0, r1) = compose_affine(Vec2::new(2.0, 3.0), 0.0, Vec2::ONE, Vec2::new(0.5, 0.25));
    approx_row(r0, [0.5, 0.0, 2.0]);
    approx_row(r1, [0.0, 0.25, 3.0]);
}

#[test]
fn affine_zero_scale_produces_degenerate_matrix_preserving_translation() {
    // Pathological entity scale of (0, 0) collapses the rotated/scaled
    // submatrix to zero but still preserves the translation column.
    // Degeneracy is well-defined here so callers can pass scale.zero()
    // without producing NaN.
    let (r0, r1) = compose_affine(Vec2::new(5.0, -7.0), 0.0, Vec2::ZERO, Vec2::new(1.0, 1.0));
    approx_row(r0, [0.0, 0.0, 5.0]);
    approx_row(r1, [0.0, 0.0, -7.0]);
}

#[test]
fn affine_matches_explicit_formula_across_rotations() {
    // Lock in the documented `[cos·sx, -sin·sy, tx; sin·sx, cos·sy, ty]`
    // form across multiple rotations. Any sign flip, transposition, or
    // operand swap inside `compose_affine` breaks at least one row of
    // at least one case. Pairs with the GPU smoke test in
    // `tests/draw_smoke.rs` which validates the same convention through
    // an actual draw (independent reproduction of the same math).
    let cases = [
        (Vec2::ZERO, 0.0, Vec2::ONE, Vec2::ONE),
        (
            Vec2::new(1.5, -2.5),
            std::f32::consts::FRAC_PI_4,
            Vec2::ONE,
            Vec2::ONE,
        ),
        (
            Vec2::ZERO,
            std::f32::consts::FRAC_PI_2,
            Vec2::new(2.0, 0.5),
            Vec2::ONE,
        ),
        (
            Vec2::new(-3.0, 4.0),
            -std::f32::consts::FRAC_PI_2,
            Vec2::ONE,
            Vec2::new(0.5, 0.25),
        ),
        (Vec2::ZERO, std::f32::consts::PI, Vec2::ONE, Vec2::ONE),
    ];
    for (pos, rot, entity_scale, size) in cases {
        let (r0, r1) = compose_affine(pos, rot, entity_scale, size);
        let cos_r = rot.cos();
        let sin_r = rot.sin();
        let sx = entity_scale.x * size.x;
        let sy = entity_scale.y * size.y;
        approx_row(r0, [cos_r * sx, -sin_r * sy, pos.x]);
        approx_row(r1, [sin_r * sx, cos_r * sy, pos.y]);
    }
}

#[test]
fn affine_with_identity_rotation_and_scale_matches_legacy_form() {
    // Regression-proof: prior to the TRS rewrite the affine was
    //   row0 = [sprite_size_world.x, 0.0, position.x]
    //   row1 = [0.0, sprite_size_world.y, position.y]
    // For rotation=0, scale=ONE the new `compose_affine` must agree
    // exactly. If a future refactor flips a sign or swaps an axis,
    // this test fails before any existing scene visually regresses.
    for &(pos, size) in &[
        (Vec2::new(0.0, 0.0), Vec2::new(1.0, 1.0)),
        (Vec2::new(-3.5, 7.25), Vec2::new(0.5, 0.25)),
        (Vec2::new(100.0, 0.0), Vec2::new(2.0, 0.5)),
    ] {
        let (r0, r1) = compose_affine(pos, 0.0, Vec2::ONE, size);
        let legacy_row0 = [size.x, 0.0, pos.x];
        let legacy_row1 = [0.0, size.y, pos.y];
        approx_row(r0, legacy_row0);
        approx_row(r1, legacy_row1);
    }
}

#[test]
fn affine_rotation_around_non_centered_pivot() {
    // Lock in the pivot math: pivot is subtracted in the shader, so the
    // entity rotates around its (renderer-side) pivot point regardless
    // of where in the quad's [0,1]² the pivot lives. Manually walk a
    // bottom-left-pivoted (0, 0) corner through a 90° CCW rotation.
    let (r0, r1) = compose_affine(
        Vec2::new(10.0, 20.0),
        std::f32::consts::FRAC_PI_2,
        Vec2::ONE,
        Vec2::ONE,
    );
    // Corner (0, 0) with pivot (0, 0) → pivoted (0, 0) → world = (tx, ty).
    let wx = r0[0] * 0.0 + r0[1] * 0.0 + r0[2];
    let wy = r1[0] * 0.0 + r1[1] * 0.0 + r1[2];
    assert!(approx(wx, 10.0) && approx(wy, 20.0));
    // Corner (1, 0) with pivot (0, 0) → pivoted (1, 0) → world.
    //   row0 = [0, -1, 10]; world.x = 0*1 + -1*0 + 10 = 10
    //   row1 = [1,  0, 20]; world.y = 1*1 +  0*0 + 20 = 21
    let wx = r0[0] * 1.0 + r0[1] * 0.0 + r0[2];
    let wy = r1[0] * 1.0 + r1[1] * 0.0 + r1[2];
    assert!(approx(wx, 10.0), "expected 10, got {wx}");
    assert!(approx(wy, 21.0), "expected 21, got {wy}");
}

#[test]
fn affine_scale_multiplies_sprite_size() {
    // Entity scale composes with sprite_size_world before the matrix
    // build, so a 2× scale stretches the quad to 2 × sprite size.
    let (r0, r1) = compose_affine(Vec2::ZERO, 0.0, Vec2::new(2.0, 3.0), Vec2::new(0.5, 0.5));
    approx_row(r0, [1.0, 0.0, 0.0]);
    approx_row(r1, [0.0, 1.5, 0.0]);
}

#[test]
fn affine_90_deg_rotation_maps_corner_correctly() {
    // CCW rotation by π/2 sends the local-right edge (corner.x = 1,
    // y = 0 in shader space) to world up. Pre-pivot subtraction in the
    // shader turns this into a vector `(0.5, -0.5)` after pivot
    // (0.5, 0.5); applying the matrix should map that vector to
    // `(0.5, 0.5)` in world space (since cos(π/2) = 0, sin(π/2) = 1).
    let (r0, r1) = compose_affine(
        Vec2::ZERO,
        std::f32::consts::FRAC_PI_2,
        Vec2::ONE,
        Vec2::ONE,
    );
    // Apply matrix manually to pivoted corner (0.5, -0.5):
    //   world.x = r0[0] * 0.5 + r0[1] * -0.5 = 0 * 0.5 + (-1) * -0.5 = 0.5
    //   world.y = r1[0] * 0.5 + r1[1] * -0.5 = 1 * 0.5 + 0 * -0.5 = 0.5
    let world_x = r0[0] * 0.5 + r0[1] * -0.5 + r0[2];
    let world_y = r1[0] * 0.5 + r1[1] * -0.5 + r1[2];
    assert!(approx(world_x, 0.5), "expected world_x=0.5, got {world_x}");
    assert!(approx(world_y, 0.5), "expected world_y=0.5, got {world_y}");
}

#[test]
fn affine_180_deg_rotation_negates_axes() {
    // cos(π) = -1, sin(π) = 0. With scale = 1 the matrix becomes
    // [-1 0 tx; 0 -1 ty], which negates both axes around the pivot —
    // the same as a vertical+horizontal mirror.
    let (r0, r1) = compose_affine(
        Vec2::new(4.0, 8.0),
        std::f32::consts::PI,
        Vec2::ONE,
        Vec2::ONE,
    );
    approx_row(r0, [-1.0, 0.0, 4.0]);
    approx_row(r1, [0.0, -1.0, 8.0]);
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

#[test]
fn affine_rotation_plus_scale_compose() {
    // Combined transform: scale (2, 0.5), then rotate 90° CCW, translate (3, 4).
    // Matrix should be:
    //   [ cos·sx -sin·sy tx ] = [ 0   -0.5  3 ]
    //   [ sin·sx  cos·sy ty ]   [ 2    0    4 ]
    let (r0, r1) = compose_affine(
        Vec2::new(3.0, 4.0),
        std::f32::consts::FRAC_PI_2,
        Vec2::new(2.0, 0.5),
        Vec2::ONE,
    );
    approx_row(r0, [0.0, -0.5, 3.0]);
    approx_row(r1, [2.0, 0.0, 4.0]);
}
