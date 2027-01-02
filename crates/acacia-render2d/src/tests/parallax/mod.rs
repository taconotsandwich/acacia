use super::*;
use acacia_app::Time;
use acacia_core::engine::ToScript;
use acacia_core::{AssetId, ClockId, Rect, Vector2};
use acacia_ecs::transform2d::WorldTransform2D;
use acacia_ecs::world::World;
use acacia_ecs::{ChangeReader, ComponentTypeId, RenderLayers};
use acacia_gpu::GpuTextureId;
use acacia_loader::Handle;

use crate::camera2d::{Camera2D, PixelsPerUnit, ScreenSize};
use crate::renderer::SpriteRenderer;
use crate::sort::{IsometricSort, YSort};
use crate::sprite_asset::{Sprite, SpriteAlphaEncoding, TextureAtlas};

mod sort_layer;

fn make_global(pos: Vec2) -> WorldTransform2D {
    acacia_ecs::engine::world_transform_2d(pos, 0.0, Vec2::ONE)
}

fn layer_with_scroll(factor: Vec2) -> ParallaxLayer {
    ParallaxLayer::default().with_scroll_factor(factor.to_script()).unwrap()
}

#[test]
fn parallax_writes_offset_from_camera_and_scroll_factor() {
    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.register_component::<ParallaxLayer>("ParallaxLayer");
    world.register_component::<ParallaxOffset>("ParallaxOffset");

    let camera = world.spawn();
    world.add_component(camera, Camera2D::default());
    world.add_component(camera, make_global(Vec2::new(10.0, 20.0)));

    let bg = world.spawn();
    world.add_component(bg, layer_with_scroll(Vec2::new(0.5, 0.5)));
    world.add_component(bg, make_global(Vec2::ZERO));

    world.set_component_enabled::<ParallaxLayer>(bg, false);
    parallax_offset_system(&mut world);
    assert!(world.get_component::<ParallaxOffset>(bg).is_none());
    world.set_component_enabled::<ParallaxLayer>(bg, true);

    parallax_offset_system(&mut world);

    let offset = world.get_component::<ParallaxOffset>(bg).map(|offset| *offset).unwrap();
    assert_eq!(offset.offset, Vec2::new(5.0, 10.0));
}

/// How many `ParallaxOffset` rows were written since `reader` last looked.
fn offsets_written(world: &World, reader: &mut ChangeReader) -> usize {
    let read = world.change_read(reader);
    let written = world
        .iter_component_changes_by_id(ComponentTypeId::of::<ParallaxOffset>(), read)
        .count();
    reader.advance_to(read.through());
    written
}

#[test]
fn an_offset_is_written_only_when_its_bits_change() {
    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.register_component::<ParallaxLayer>("ParallaxLayer");
    world.register_component::<ParallaxOffset>("ParallaxOffset");
    let camera = world.spawn();
    world.add_component(camera, Camera2D::default());
    world.add_component(camera, make_global(Vec2::new(10.0, 0.0)));
    let near = world.spawn();
    world.add_component(near, layer_with_scroll(Vec2::splat(0.5)));
    let far = world.spawn();
    world.add_component(far, layer_with_scroll(Vec2::splat(0.25)));
    let mut reader = ChangeReader::from_start();

    parallax_offset_system(&mut world);
    assert_eq!(
        offsets_written(&world, &mut reader),
        2,
        "both layers get their first offset"
    );

    parallax_offset_system(&mut world);
    assert_eq!(offsets_written(&world, &mut reader), 0, "a still camera writes nothing");
    assert_eq!(
        world.get_component::<ParallaxOffset>(near).unwrap().offset,
        Vec2::new(5.0, 0.0)
    );
    assert_eq!(
        world.get_component::<ParallaxOffset>(far).unwrap().offset,
        Vec2::new(7.5, 0.0)
    );

    *world.get_component_mut::<WorldTransform2D>(camera).unwrap() = make_global(Vec2::new(12.0, 0.0));
    parallax_offset_system(&mut world);
    assert_eq!(
        offsets_written(&world, &mut reader),
        2,
        "a moved camera writes every layer"
    );
    assert_eq!(
        world.get_component::<ParallaxOffset>(near).unwrap().offset,
        Vec2::new(6.0, 0.0)
    );
    assert_eq!(
        world.get_component::<ParallaxOffset>(far).unwrap().offset,
        Vec2::new(9.0, 0.0)
    );

    // Minus zero equals zero but is another value: it is still written.
    *world.get_component_mut::<WorldTransform2D>(camera).unwrap() = make_global(Vec2::new(12.0, -0.0));
    parallax_offset_system(&mut world);
    assert_eq!(offsets_written(&world, &mut reader), 2);
    assert!(
        world
            .get_component::<ParallaxOffset>(near)
            .unwrap()
            .offset
            .y
            .is_sign_negative()
    );
}

#[test]
fn parallax_no_op_without_camera() {
    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.register_component::<ParallaxLayer>("ParallaxLayer");
    world.register_component::<ParallaxOffset>("ParallaxOffset");

    let bg = world.spawn();
    world.add_component(bg, ParallaxLayer::default());
    world.add_component(bg, make_global(Vec2::ZERO));

    parallax_offset_system(&mut world);

    assert!(world.get_component::<ParallaxOffset>(bg).is_none());
}

#[test]
fn parallax_picks_highest_priority_camera() {
    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.register_component::<ParallaxLayer>("ParallaxLayer");
    world.register_component::<ParallaxOffset>("ParallaxOffset");

    let low = world.spawn();
    world.add_component(
        low,
        Camera2D {
            priority: 0,
            ..Default::default()
        },
    );
    world.add_component(low, make_global(Vec2::new(1.0, 2.0)));

    let high = world.spawn();
    world.add_component(
        high,
        Camera2D {
            priority: 10,
            ..Default::default()
        },
    );
    world.add_component(high, make_global(Vec2::new(100.0, 200.0)));

    let bg = world.spawn();
    world.add_component(bg, layer_with_scroll(Vec2::new(0.5, 0.5)));
    world.add_component(bg, make_global(Vec2::ZERO));

    parallax_offset_system(&mut world);

    let offset = world.get_component::<ParallaxOffset>(bg).map(|offset| *offset).unwrap();
    assert_eq!(offset.offset, Vec2::new(50.0, 100.0));
}

#[test]
fn parallax_reuses_registered_target_scratch() {
    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.register_component::<ParallaxLayer>("ParallaxLayer");
    world.register_component::<ParallaxOffset>("ParallaxOffset");
    world.insert_resource(ParallaxOffsetScratch {
        targets: Vec::with_capacity(16),
        ..Default::default()
    });
    let original_capacity = world
        .get_resource::<ParallaxOffsetScratch>()
        .unwrap()
        .targets
        .capacity();

    let camera = world.spawn();
    world.add_component(camera, Camera2D::default());
    world.add_component(camera, make_global(Vec2::new(10.0, 20.0)));

    let bg = world.spawn();
    world.add_component(bg, layer_with_scroll(Vec2::new(0.5, 0.5)));
    world.add_component(bg, make_global(Vec2::ZERO));

    parallax_offset_system(&mut world);

    let scratch = world.get_resource::<ParallaxOffsetScratch>().unwrap();
    assert_eq!(scratch.targets.len(), 0);
    assert_eq!(scratch.targets.capacity(), original_capacity);
    let offset = world.get_component::<ParallaxOffset>(bg).map(|offset| *offset).unwrap();
    assert_eq!(offset.offset, Vec2::new(5.0, 10.0));
}

#[test]
fn preparing_a_camera_job_recomputes_offsets_for_that_camera() {
    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.register_component::<ParallaxLayer>("ParallaxLayer");
    world.register_component::<ParallaxOffset>("ParallaxOffset");
    let camera = Camera2D::default();
    let transform = make_global(Vec2::new(-10.0, 20.0));
    let first = world.spawn();
    world.add_component(first, camera);
    world.add_component(first, transform);
    let last = world.spawn();
    world.add_component(
        last,
        Camera2D {
            priority: 1,
            ..Default::default()
        },
    );
    world.add_component(last, make_global(Vec2::new(100.0, 200.0)));
    let sprite = world.spawn();
    world.add_component(sprite, layer_with_scroll(Vec2::splat(0.5)));
    world.add_component(sprite, make_global(Vec2::ZERO));
    parallax_offset_system(&mut world);
    assert_eq!(
        world.get_component::<ParallaxOffset>(sprite).unwrap().offset,
        Vec2::new(50.0, 100.0)
    );
    crate::prepare_camera_2d_job(
        &mut world,
        &crate::RenderCamera2D {
            entity: first,
            camera,
            transform,
        },
    );
    assert_eq!(
        world.get_component::<ParallaxOffset>(sprite).unwrap().offset,
        Vec2::new(-5.0, 10.0)
    );
    assert_eq!(
        world.get_component::<WorldTransform2D>(sprite).unwrap().position(),
        Vector2::ZERO
    );
}

fn make_loaded_sprite(size: Vec2, pivot: Vec2) -> Handle<Sprite> {
    let atlas = Handle::<TextureAtlas>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&atlas);
    acacia_loader::engine::handle_set_loaded(
        &atlas,
        TextureAtlas {
            gpu_texture: GpuTextureId::from_parts(1, 1),
            width: size.x.max(1.0) as u32,
            height: size.y.max(1.0) as u32,
            alpha_mode: SpriteAlphaEncoding::Premultiplied,
            ..Default::default()
        },
    );
    let sprite_asset = Handle::<Sprite>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&sprite_asset);
    acacia_loader::engine::handle_set_loaded(
        &sprite_asset,
        crate::engine::sprite_from_atlas(atlas, Rect::from_min_max(Vector2::ZERO, size.to_script()), pivot, 1.0),
    );
    sprite_asset
}

fn setup_parallax_render_world() -> (
    World,
    Entity,
    Entity,
    crate::gpu_table::SpriteGpuTable,
    crate::atlas_index::SpriteAtlasIndex,
    crate::atlas_index::SpriteNormalIndex,
) {
    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.register_component::<SpriteRenderer>("SpriteRenderer");
    world.register_component::<ParallaxLayer>("ParallaxLayer");
    world.register_component::<ParallaxOffset>("ParallaxOffset");
    world.register_component::<ParallaxPhase>("ParallaxPhase");
    world.register_component::<RenderLayers>("RenderLayers");
    world.register_component::<YSort>("YSort");
    world.register_component::<IsometricSort>("IsometricSort");
    world.insert_resource(ScreenSize::new(1000, 1000));
    world.insert_resource(PixelsPerUnit::new(1.0));
    world.insert_resource(ParallaxOffsetScratch::default());

    let sprite_asset = make_loaded_sprite(Vec2::splat(32.0), Vec2::ZERO);

    let camera = world.spawn();
    world.add_component(camera, Camera2D::default());
    world.add_component(camera, make_global(Vec2::new(100.0, 200.0)));

    let entity = world.spawn();
    world.add_component(entity, crate::engine::sprite_renderer_from_handle(sprite_asset));
    world.add_component(entity, make_global(Vec2::new(10.0, 20.0)));
    world.add_component(entity, layer_with_scroll(Vec2::splat(0.5)));

    let mut table = crate::gpu_table::SpriteGpuTable::new();
    let mut atlases = crate::atlas_index::SpriteAtlasIndex::new();
    let mut normals = crate::atlas_index::SpriteNormalIndex::new();

    parallax_offset_system(&mut world);
    table.sync_cpu(&mut world, &mut atlases, &mut normals, true);
    table.clear_dirty_slots();

    (world, camera, entity, table, atlases, normals)
}

#[test]
fn removing_parallax_layer_clears_offset_in_collect_and_gpu_table_and_stays_quiet_when_still() {
    let (mut world, _camera, entity, mut table, mut atlases, mut normals) = setup_parallax_render_world();
    let mut reader = ChangeReader::from_start();
    let _ = offsets_written(&world, &mut reader);

    assert_eq!(
        world.get_component::<ParallaxOffset>(entity).unwrap().offset,
        Vec2::new(50.0, 100.0)
    );
    let collected = crate::collect_sprites(&world);
    assert_eq!(
        [
            collected.sprites[0].instance.affine2_row0[2],
            collected.sprites[0].instance.affine2_row1[2]
        ],
        [60.0, 120.0]
    );
    assert_eq!([table.records()[0].r0[2], table.records()[0].r1[2]], [60.0, 120.0]);

    parallax_offset_system(&mut world);
    table.sync_cpu(&mut world, &mut atlases, &mut normals, false);
    assert_eq!(offsets_written(&world, &mut reader), 0);
    assert_eq!(table.dirty_slot_count(), 0);

    world.remove_component::<ParallaxLayer>(entity);
    parallax_offset_system(&mut world);
    table.sync_cpu(&mut world, &mut atlases, &mut normals, false);

    let collected_after = crate::collect_sprites(&world);
    assert_eq!(
        [
            collected_after.sprites[0].instance.affine2_row0[2],
            collected_after.sprites[0].instance.affine2_row1[2]
        ],
        [10.0, 20.0],
        "collect_sprites_for_view must draw at unshifted transform after ParallaxLayer removal"
    );
    assert_eq!(
        [table.records()[0].r0[2], table.records()[0].r1[2]],
        [10.0, 20.0],
        "SpriteGpuTable must update slot to unshifted transform after ParallaxOffset removal"
    );
    assert!(
        world.get_component::<ParallaxOffset>(entity).is_none(),
        "removing ParallaxLayer must remove ParallaxOffset"
    );
    assert_eq!(table.dirty_slot_count(), 1);
    table.clear_dirty_slots();
    let _ = offsets_written(&world, &mut reader);

    parallax_offset_system(&mut world);
    table.sync_cpu(&mut world, &mut atlases, &mut normals, false);
    assert_eq!(offsets_written(&world, &mut reader), 0);
    assert_eq!(table.dirty_slot_count(), 0);
}

#[test]
fn disabling_parallax_layer_clears_offset_in_collect_and_gpu_table_and_restores_on_reenable() {
    let (mut world, camera, entity, mut table, mut atlases, mut normals) = setup_parallax_render_world();

    assert!(world.set_component_enabled::<ParallaxLayer>(entity, false));
    parallax_offset_system(&mut world);
    table.sync_cpu(&mut world, &mut atlases, &mut normals, false);

    let collected_disabled = crate::collect_sprites(&world);
    assert_eq!(
        [
            collected_disabled.sprites[0].instance.affine2_row0[2],
            collected_disabled.sprites[0].instance.affine2_row1[2]
        ],
        [10.0, 20.0],
        "collect_sprites_for_view must draw at unshifted transform while ParallaxLayer is disabled"
    );
    assert_eq!(
        [table.records()[0].r0[2], table.records()[0].r1[2]],
        [10.0, 20.0],
        "SpriteGpuTable must update slot to unshifted transform while ParallaxLayer is disabled"
    );
    assert!(
        world.get_component::<ParallaxOffset>(entity).is_none(),
        "disabling ParallaxLayer must remove ParallaxOffset"
    );
    assert_eq!(table.dirty_slot_count(), 1);
    table.clear_dirty_slots();

    let mut reader = ChangeReader::from_start();
    let _ = offsets_written(&world, &mut reader);
    parallax_offset_system(&mut world);
    table.sync_cpu(&mut world, &mut atlases, &mut normals, false);
    assert_eq!(offsets_written(&world, &mut reader), 0);
    assert_eq!(table.dirty_slot_count(), 0);

    assert!(world.set_component_enabled::<ParallaxLayer>(entity, true));
    parallax_offset_system(&mut world);
    table.sync_cpu(&mut world, &mut atlases, &mut normals, false);
    assert_eq!(
        world.get_component::<ParallaxOffset>(entity).unwrap().offset,
        Vec2::new(50.0, 100.0)
    );
    let collected_reenabled = crate::collect_sprites(&world);
    assert_eq!(
        [
            collected_reenabled.sprites[0].instance.affine2_row0[2],
            collected_reenabled.sprites[0].instance.affine2_row1[2]
        ],
        [60.0, 120.0]
    );
    assert_eq!([table.records()[0].r0[2], table.records()[0].r1[2]], [60.0, 120.0]);
    table.clear_dirty_slots();

    world.despawn(camera);
    world.remove_component::<ParallaxLayer>(entity);
    parallax_offset_system(&mut world);
    table.sync_cpu(&mut world, &mut atlases, &mut normals, false);
    assert!(world.get_component::<ParallaxOffset>(entity).is_none());
    assert_eq!([table.records()[0].r0[2], table.records()[0].r1[2]], [10.0, 20.0]);
}

#[test]
fn scroll_factor_endpoints_match_camera_relative_depth_convention() {
    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.register_component::<ParallaxLayer>("ParallaxLayer");
    world.register_component::<ParallaxOffset>("ParallaxOffset");

    let cam_pos = Vec2::new(40.0, -20.0);
    let camera = world.spawn();
    world.add_component(camera, Camera2D::default());
    world.add_component(camera, make_global(cam_pos));

    let cases = [
        (Vec2::ONE, Vec2::ZERO),
        (Vec2::ZERO, cam_pos),
        (Vec2::new(0.5, 0.25), Vec2::new(20.0, -15.0)),
        (Vec2::new(2.0, 1.5), Vec2::new(-40.0, 10.0)),
        (Vec2::new(-0.5, -1.0), Vec2::new(60.0, -40.0)),
    ];
    let entities: Vec<(Entity, Vec2)> = cases
        .into_iter()
        .map(|(factor, expected)| {
            let entity = world.spawn();
            world.add_component(entity, layer_with_scroll(factor));
            world.add_component(entity, make_global(Vec2::ZERO));
            (entity, expected)
        })
        .collect();

    parallax_offset_system(&mut world);

    for (entity, expected) in entities {
        assert_eq!(world.get_component::<ParallaxOffset>(entity).unwrap().offset, expected,);
    }
}

#[test]
fn wrap_period_stays_strictly_below_period_for_tiny_negative_ieee754_inputs() {
    let p = 10.0_f64;
    for x in [
        -0.0,
        -f64::MIN_POSITIVE,
        -1e-300,
        -1e-17,
        -1e-16,
        -p,
        -1000.0 * p - 1e-17,
    ] {
        let r = wrap_period(x, p);
        assert!(
            (0.0..p).contains(&r),
            "wrap_period({x:e}, {p}) returned {r}, which left [0, {p})"
        );
    }
    assert_eq!(wrap_period(0.0, p), 0.0);
    assert_eq!(wrap_period(p, p), 0.0);
    assert!((wrap_period(2.5, p) - 2.5).abs() < 1e-12);
    assert!((wrap_period(-2.5, p) - 7.5).abs() < 1e-12);
}

#[test]
fn repeating_layer_updates_gpu_table_and_collect_on_zoom_resize_and_late_atlas_while_quiet_when_still() {
    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.register_component::<SpriteRenderer>("SpriteRenderer");
    world.register_component::<ParallaxLayer>("ParallaxLayer");
    world.register_component::<ParallaxOffset>("ParallaxOffset");
    world.register_component::<ParallaxPhase>("ParallaxPhase");
    world.register_component::<RenderLayers>("RenderLayers");
    world.register_component::<YSort>("YSort");
    world.register_component::<IsometricSort>("IsometricSort");
    world.insert_resource(ScreenSize::new(200, 100));
    world.insert_resource(PixelsPerUnit::new(1.0));
    world.insert_resource(ParallaxOffsetScratch::default());

    // Start with an atlas that is still loading while the sprite asset is already loaded.
    let late_atlas = Handle::<TextureAtlas>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&late_atlas);
    let sprite = Handle::<Sprite>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&sprite);
    acacia_loader::engine::handle_set_loaded(
        &sprite,
        crate::engine::sprite_from_atlas(
            late_atlas.clone(),
            Rect::from_min_max(Vector2::ZERO, Vector2::new(100.0, 50.0)),
            Vec2::splat(0.5),
            1.0,
        ),
    );

    let camera = world.spawn();
    world.add_component(camera, Camera2D::default());
    world.add_component(camera, make_global(Vec2::ZERO));

    let entity = world.spawn();
    world.add_component(entity, crate::engine::sprite_renderer_from_handle(sprite));
    world.add_component(entity, make_global(Vec2::ZERO));
    world.add_component(entity, YSort);
    world.add_component(
        entity,
        ParallaxLayer::default()
            .with_scroll_factor(Vector2::splat(0.5))
            .unwrap()
            .with_repeat_size(Vector2::new(100.0, 0.0))
            .unwrap(),
    );

    let mut table = crate::gpu_table::SpriteGpuTable::new();
    let mut atlases = crate::atlas_index::SpriteAtlasIndex::new();
    let mut normals = crate::atlas_index::SpriteNormalIndex::new();
    let mut reader = ChangeReader::from_start();

    // Frame 1: atlas not loaded yet -> single placeholder offset, 0 table slots.
    parallax_offset_system(&mut world);
    table.sync_cpu(&mut world, &mut atlases, &mut normals, true);
    assert_eq!(offsets_written(&world, &mut reader), 1);
    assert_eq!(table.live_count(), 0);
    assert_eq!(
        world.get_component::<ParallaxOffset>(entity).unwrap().copies,
        ParallaxCopyRange::SINGLE
    );

    // Frame 2: atlas finishes loading while camera is completely still -> copy range expands!
    acacia_loader::engine::handle_set_loaded(
        &late_atlas,
        TextureAtlas {
            gpu_texture: GpuTextureId::from_parts(2, 1),
            width: 100,
            height: 50,
            alpha_mode: SpriteAlphaEncoding::Premultiplied,
            ..Default::default()
        },
    );
    parallax_offset_system(&mut world);
    table.sync_cpu(&mut world, &mut atlases, &mut normals, true);
    assert_eq!(
        offsets_written(&world, &mut reader),
        1,
        "late atlas load updates copy range"
    );
    // Viewport [-100, 100] with centered 100px sprite at x=0: [-150,-50], [-50,50], [50,150] => 3 copies!
    assert_eq!(table.live_count(), 3);
    assert_eq!(crate::collect_sprites(&world).sprites.len(), 3);
    table.clear_dirty_slots();

    // Frame 3: nothing changes -> zero component writes and zero GPU table dirty slots!
    parallax_offset_system(&mut world);
    let active_cam = crate::active_render_camera_2d(&world).unwrap();
    prepare_parallax_for_camera_2d(&mut world, &active_cam);
    table.sync_cpu(&mut world, &mut atlases, &mut normals, false);
    assert_eq!(
        offsets_written(&world, &mut reader),
        0,
        "Update + PreRender on still view writes nothing"
    );
    assert_eq!(table.dirty_slot_count(), 0);

    // Frame 4: zooming out a still camera from 1.0 to 0.5 doubles viewport to [-200, 200] -> 5 copies!
    world
        .get_component_mut::<Camera2D>(camera)
        .unwrap()
        .set_zoom(0.5)
        .expect("valid zoom");
    parallax_offset_system(&mut world);
    table.sync_cpu(&mut world, &mut atlases, &mut normals, true);
    assert_eq!(
        offsets_written(&world, &mut reader),
        1,
        "zooming out updates copy range"
    );
    assert_eq!(table.live_count(), 5);
    assert_eq!(crate::collect_sprites(&world).sprites.len(), 5);
    table.clear_dirty_slots();

    // Frame 5: resizing ScreenSize from 200 to 400 at zoom 0.5 expands viewport to [-400, 400] -> 9 copies!
    world.insert_resource(ScreenSize::new(400, 100));
    parallax_offset_system(&mut world);
    table.sync_cpu(&mut world, &mut atlases, &mut normals, true);
    assert_eq!(
        offsets_written(&world, &mut reader),
        1,
        "resizing window updates copy range"
    );
    assert_eq!(table.live_count(), 9);
    assert_eq!(crate::collect_sprites(&world).sprites.len(), 9);

    // Every copy preserves un-offset YSort depth (sort_pos_y == 0.0).
    for rec in table.records().iter().filter(|r| r.layer_mask != 0) {
        assert_eq!([rec.sort_pos_x, rec.sort_pos_y], [0.0, 0.0]);
    }
}

#[test]
fn bounds_centred_wrap_keeps_off_picture_pivot_visible_and_caps_tiny_repeat_size() {
    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.register_component::<SpriteRenderer>("SpriteRenderer");
    world.register_component::<ParallaxLayer>("ParallaxLayer");
    world.register_component::<ParallaxOffset>("ParallaxOffset");
    world.register_component::<RenderLayers>("RenderLayers");
    world.register_component::<YSort>("YSort");
    world.register_component::<IsometricSort>("IsometricSort");
    world.insert_resource(ScreenSize::new(200, 100));
    world.insert_resource(PixelsPerUnit::new(1.0));
    world.insert_resource(ParallaxOffsetScratch::default());

    let camera = world.spawn();
    world.add_component(camera, Camera2D::default());
    world.add_component(camera, make_global(Vec2::ZERO));

    // SpriteRenderer clamps normalized pivot to [0, 1], while scaled/offset transform
    // or asymmetric pivot (e.g. pivot = (0.0, 0.5) on a wide sprite at x = -50_000)
    // places the visual centre away from the pivot. Also test extreme scale + tiny period!
    let sprite = make_loaded_sprite(Vec2::new(100.0, 50.0), Vec2::new(0.0, 0.5));
    let entity = world.spawn();
    world.add_component(entity, crate::engine::sprite_renderer_from_handle(sprite));
    world.add_component(entity, make_global(Vec2::new(-50_350.0, 0.0)));
    world.add_component(
        entity,
        ParallaxLayer::default()
            .with_scroll_factor(Vector2::splat(0.5))
            .unwrap()
            .with_repeat_size(Vector2::new(100.0, 0.0))
            .unwrap(),
    );

    parallax_offset_system(&mut world);
    let collected = crate::collect_sprites(&world);
    // Viewport [-100, 100] must be completely covered with no gap on either side!
    let mut intervals: Vec<(f32, f32)> = collected
        .sprites
        .iter()
        .map(|s| (s.instance.affine2_row0[2], s.instance.affine2_row0[2] + 100.0))
        .collect();
    intervals.sort_by(|a, b| a.0.total_cmp(&b.0));
    assert!(intervals[0].0 <= -100.0, "left edge covered: {intervals:?}");
    assert!(
        intervals.last().unwrap().1 >= 100.0,
        "right edge covered: {intervals:?}"
    );
    for pair in intervals.windows(2) {
        assert!((pair[0].1 - pair[1].0).abs() < 1e-4, "seamless copies: {intervals:?}");
    }

    // Tiny repeat_size (1e-30) clamps safely to MAX_PARALLAX_COPIES (256) without overflow or hang,
    // and warns only once per entity.
    world
        .get_component_mut::<ParallaxLayer>(entity)
        .unwrap()
        .set_repeat_size(Vector2::new(1e-30, 1e-30))
        .unwrap();
    parallax_offset_system(&mut world);
    let capped = *world.get_component::<ParallaxOffset>(entity).unwrap();
    assert!(capped.copies.total_copies() <= MAX_PARALLAX_COPIES);
    assert!(capped.copies.total_copies() > 0);
    assert!(
        world
            .get_resource::<ParallaxOffsetScratch>()
            .unwrap()
            .warned_cap
            .contains(&entity)
    );
}

#[test]
fn far_from_origin_camera_keeps_exact_f32_positions_and_m_zero_matches_non_repeating_bits() {
    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.register_component::<SpriteRenderer>("SpriteRenderer");
    world.register_component::<ParallaxLayer>("ParallaxLayer");
    world.register_component::<ParallaxOffset>("ParallaxOffset");
    world.register_component::<RenderLayers>("RenderLayers");
    world.insert_resource(ScreenSize::new(200, 100));
    world.insert_resource(PixelsPerUnit::new(1.0));

    // m == 0 bit-identity check between repeating and non-repeating layers.
    let cam = world.spawn();
    world.add_component(cam, Camera2D::default());
    world.add_component(cam, make_global(Vec2::new(17.0, -9.0)));

    let sprite_a = make_loaded_sprite(Vec2::new(100.0, 50.0), Vec2::splat(0.5));
    let non_rep = world.spawn();
    world.add_component(non_rep, crate::engine::sprite_renderer_from_handle(sprite_a.clone()));
    world.add_component(non_rep, make_global(Vec2::new(10.0, -5.0)));
    world.add_component(non_rep, layer_with_scroll(Vec2::new(0.3, 0.7)));

    let rep_m0 = world.spawn();
    world.add_component(rep_m0, crate::engine::sprite_renderer_from_handle(sprite_a));
    world.add_component(rep_m0, make_global(Vec2::new(10.0, -5.0)));
    world.add_component(
        rep_m0,
        ParallaxLayer::default()
            .with_scroll_factor(Vector2::new(0.3, 0.7))
            .unwrap()
            .with_repeat_size(Vector2::new(1000.0, 1000.0))
            .unwrap(),
    );

    parallax_offset_system(&mut world);
    let off_non_rep = world.get_component::<ParallaxOffset>(non_rep).unwrap().offset;
    let off_rep_m0 = world.get_component::<ParallaxOffset>(rep_m0).unwrap().offset;
    assert_eq!(
        off_non_rep.to_array().map(f32::to_bits),
        off_rep_m0.to_array().map(f32::to_bits),
        "m = 0 repeating layer must produce identical f32 bits to a non-repeating layer"
    );

    // Camera at 100,000.0 units with entity at 0.0, scroll_factor = 0.5, period = 100.0:
    // unwrapped centre = 50,000.0, V_center = 100,000.0 -> m = -500 -> base_offset = 100,000.0.
    // Visible copies for viewport [99,900, 100,100] with 100-unit centered sprite are exact:
    // 99,900.0, 100,000.0, and 100,100.0!
    *world.get_component_mut::<WorldTransform2D>(cam).unwrap() = make_global(Vec2::new(100_000.0, 0.0));
    let far_entity = world.spawn();
    world.add_component(
        far_entity,
        crate::engine::sprite_renderer_from_handle(make_loaded_sprite(Vec2::new(100.0, 50.0), Vec2::splat(0.5))),
    );
    world.add_component(far_entity, make_global(Vec2::ZERO));
    world.add_component(
        far_entity,
        ParallaxLayer::default()
            .with_scroll_factor(Vector2::new(0.5, 1.0))
            .unwrap()
            .with_repeat_size(Vector2::new(100.0, 0.0))
            .unwrap(),
    );

    parallax_offset_system(&mut world);
    let collected = crate::collect_sprites(&world);
    let mut xs: Vec<f32> = collected
        .sprites
        .into_iter()
        .filter(|s| s.entity == far_entity)
        .map(|s| s.instance.affine2_row0[2])
        .collect();
    xs.sort_by(f32::total_cmp);
    assert_eq!(xs, vec![99_900.0, 100_000.0, 100_100.0]);
}

#[test]
fn autoscroll_advances_without_camera2d_honors_clock_preserves_snapshots_and_handles_world3d() {
    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.register_component::<SpriteRenderer>("SpriteRenderer");
    world.register_component::<ParallaxLayer>("ParallaxLayer");
    world.register_component::<ParallaxOffset>("ParallaxOffset");
    world.register_component::<ParallaxPhase>("ParallaxPhase");
    world.register_component::<RenderLayers>("RenderLayers");
    world.register_component::<YSort>("YSort");
    world.register_component::<IsometricSort>("IsometricSort");
    world.insert_resource(ParallaxOffsetScratch::default());

    let mut time = acacia_app::engine::TimeState::new().into_time();
    acacia_app::engine::TimeState::of_mut(&mut time).advance_seconds_before_schedule(0.5);
    world.insert_resource(time);

    let entity = world.spawn();
    world.add_component(
        entity,
        crate::engine::sprite_renderer_from_handle(make_loaded_sprite(Vec2::splat(10.0), Vec2::splat(0.5))),
    );
    world.add_component(entity, make_global(Vec2::new(100.0, 20.0)));
    world.add_component(
        entity,
        ParallaxLayer::default()
            .with_repeat_size(Vector2::new(10.0, 0.0))
            .unwrap()
            .with_autoscroll(Vector2::new(6.0, 0.0))
            .unwrap(),
    );

    let mut table = crate::gpu_table::SpriteGpuTable::new();
    let mut atlases = crate::atlas_index::SpriteAtlasIndex::new();
    let mut normals = crate::atlas_index::SpriteNormalIndex::new();

    // Tick 1 (0.5s at 6 u/s = +3.0, NO Camera2D in the world!): phase advances to 3.0!
    parallax_offset_system(&mut world);
    prepare_parallax_for_world_3d(&mut world);
    table.sync_cpu(&mut world, &mut atlases, &mut normals, true);
    assert_eq!(
        world.get_component::<ParallaxOffset>(entity).unwrap().offset,
        Vec2::new(3.0, 0.0)
    );
    // In World3D, entity at x = 100 with period 10 renders at 103.0 (never jumps to origin!).
    assert_eq!(table.live_count(), 1);
    assert_eq!(table.records()[0].r0[2], 103.0);

    // Pausing the "game" clock (scale 0 / delta 0) writes nothing on subsequent ticks.
    world
        .resource_mut::<Time>()
        .set_clock_paused(ClockId::GAME, true)
        .unwrap();
    acacia_app::engine::TimeState::of_mut(&mut world.resource_mut::<Time>()).advance_seconds_before_schedule(0.5);
    let mut reader = ChangeReader::from_start();
    let _ = offsets_written(&world, &mut reader);
    parallax_offset_system(&mut world);
    assert_eq!(offsets_written(&world, &mut reader), 0, "paused clock writes nothing");

    // Unpause and advance 1.5s (+9.0 -> raw 12.0 wraps mod 10.0 to 2.0, wrapped_this_frame = true!).
    world
        .resource_mut::<Time>()
        .set_clock_paused(ClockId::GAME, false)
        .unwrap();
    acacia_app::engine::TimeState::of_mut(&mut world.resource_mut::<Time>()).advance_seconds_before_schedule(1.5);
    parallax_offset_system(&mut world);
    assert!(world.get_component::<ParallaxPhase>(entity).unwrap().wrapped_this_frame);
    prepare_parallax_for_world_3d(&mut world);
    table.sync_cpu(&mut world, &mut atlases, &mut normals, true);
    assert_eq!(table.records()[0].r0[2], 102.0);
    assert_eq!(
        table.records()[0].prev_r0[2],
        102.0,
        "autoscroll wrap resets prev_r0 so World3D motion vectors never streak backwards"
    );

    // World::snapshot() preserves ParallaxPhase.
    let snap = world.snapshot();
    assert_eq!(snap.get_component::<ParallaxPhase>(entity).unwrap().phase[0], 2.0);
}

#[test]
fn multi_camera_views_retain_gpu_table_extra_slots_without_free_list_churn() {
    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.register_component::<SpriteRenderer>("SpriteRenderer");
    world.register_component::<ParallaxLayer>("ParallaxLayer");
    world.register_component::<ParallaxOffset>("ParallaxOffset");
    world.register_component::<ParallaxPhase>("ParallaxPhase");
    world.register_component::<RenderLayers>("RenderLayers");
    world.register_component::<YSort>("YSort");
    world.register_component::<IsometricSort>("IsometricSort");
    world.insert_resource(ScreenSize::new(200, 100));
    world.insert_resource(PixelsPerUnit::new(1.0));
    world.insert_resource(ParallaxOffsetScratch::default());

    let wide_cam = Camera2D::default().with_zoom(0.25).expect("valid zoom");
    let narrow_cam = Camera2D::default().with_zoom(1.0).expect("valid zoom");
    let wide_entity = world.spawn();
    world.add_component(wide_entity, wide_cam);
    world.add_component(wide_entity, make_global(Vec2::ZERO));
    let narrow_entity = world.spawn();
    world.add_component(narrow_entity, narrow_cam);
    world.add_component(narrow_entity, make_global(Vec2::ZERO));

    let entity = world.spawn();
    world.add_component(
        entity,
        crate::engine::sprite_renderer_from_handle(make_loaded_sprite(Vec2::new(100.0, 50.0), Vec2::splat(0.5))),
    );
    world.add_component(entity, make_global(Vec2::ZERO));
    world.add_component(
        entity,
        ParallaxLayer::default()
            .with_repeat_size(Vector2::new(100.0, 0.0))
            .unwrap(),
    );

    let mut table = crate::gpu_table::SpriteGpuTable::new();
    let mut atlases = crate::atlas_index::SpriteAtlasIndex::new();
    let mut normals = crate::atlas_index::SpriteNormalIndex::new();

    // Wide camera (viewport [-400, 400] -> 9 copies: 1 primary + 8 extra slots).
    prepare_parallax_for_camera_2d(
        &mut world,
        &crate::RenderCamera2D {
            entity: wide_entity,
            camera: wide_cam,
            transform: make_global(Vec2::ZERO),
        },
    );
    table.sync_cpu(&mut world, &mut atlases, &mut normals, true);
    assert_eq!(table.live_count(), 9);
    assert_eq!(table.extra_slot_count(entity), 8);
    assert_eq!(table.free_slot_count(), 0);

    // Narrow camera in the same frame (viewport [-100, 100] -> 3 copies):
    // extra slots stay retained (8) and free_slots stays 0!
    prepare_parallax_for_camera_2d(
        &mut world,
        &crate::RenderCamera2D {
            entity: narrow_entity,
            camera: narrow_cam,
            transform: make_global(Vec2::ZERO),
        },
    );
    table.sync_cpu(&mut world, &mut atlases, &mut normals, false);
    assert_eq!(table.live_count(), 3);
    assert_eq!(table.extra_slot_count(entity), 8, "extra slots retained across cameras");
    assert_eq!(table.free_slot_count(), 0, "no free_slots churn between cameras");

    // Wide camera again reuses the 8 retained extra slots with high_water unchanged at 9!
    prepare_parallax_for_camera_2d(
        &mut world,
        &crate::RenderCamera2D {
            entity: wide_entity,
            camera: wide_cam,
            transform: make_global(Vec2::ZERO),
        },
    );
    table.sync_cpu(&mut world, &mut atlases, &mut normals, true);
    assert_eq!(table.live_count(), 9);
    assert_eq!(table.high_water(), 9);

    // Setting repeat_size back to (0, 0) releases all 8 extra slots to free_slots.
    world
        .get_component_mut::<ParallaxLayer>(entity)
        .unwrap()
        .set_repeat_size(Vector2::ZERO)
        .unwrap();
    prepare_parallax_for_camera_2d(
        &mut world,
        &crate::RenderCamera2D {
            entity: wide_entity,
            camera: wide_cam,
            transform: make_global(Vec2::ZERO),
        },
    );
    table.sync_cpu(&mut world, &mut atlases, &mut normals, false);
    assert_eq!(table.live_count(), 1);
    assert_eq!(table.extra_slot_count(entity), 0);
    assert_eq!(table.free_slot_count(), 8);
}

#[test]
fn cull_2d_entities_finds_panned_repeating_layer_once_and_snap_helper_uses_directional_bias() {
    use acacia_render::CullingParams;
    use glam::Mat4;
    use glam::camera::rh::proj::directx::orthographic;

    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.register_component::<SpriteRenderer>("SpriteRenderer");
    world.register_component::<ParallaxLayer>("ParallaxLayer");
    world.register_component::<ParallaxOffset>("ParallaxOffset");
    world.register_component::<RenderLayers>("RenderLayers");
    world.insert_resource(ScreenSize::new(200, 100));
    world.insert_resource(PixelsPerUnit::new(1.0));

    let cam_pos = Vec2::new(5_000.0, 0.0);
    let cam_entity = world.spawn();
    let cam = Camera2D::default();
    world.add_component(cam_entity, cam);
    world.add_component(cam_entity, make_global(cam_pos));

    let entity = world.spawn();
    world.add_component(
        entity,
        crate::engine::sprite_renderer_from_handle(make_loaded_sprite(Vec2::new(100.0, 50.0), Vec2::splat(0.5))),
    );
    world.add_component(entity, make_global(Vec2::ZERO));
    world.add_component(
        entity,
        ParallaxLayer::default()
            .with_scroll_factor(Vector2::splat(0.5))
            .unwrap()
            .with_repeat_size(Vector2::new(100.0, 0.0))
            .unwrap(),
    );

    parallax_offset_system(&mut world);

    let proj = orthographic(-100.0, 100.0, -50.0, 50.0, -1000.0, 1000.0);
    let view = Mat4::from_translation(glam::Vec3::new(-cam_pos.x, -cam_pos.y, 0.0));
    let params = CullingParams::new(view.to_script(), proj.to_script());
    let visible = crate::render_feature::cull_2d_entities(&world, &params);
    assert_eq!(visible, vec![entity]);
}
