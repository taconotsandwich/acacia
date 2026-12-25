use super::*;
use acacia_ecs::transform2d::WorldTransform2D;
use acacia_ecs::world::World;
use acacia_ecs::{ChangeReader, ComponentTypeId};

use crate::camera2d::Camera2D;

fn make_global(pos: Vec2) -> WorldTransform2D {
    acacia_ecs::engine::world_transform_2d(pos, 0.0, Vec2::ONE)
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
    world.add_component(
        bg,
        ParallaxLayer {
            scroll_factor: Vec2::new(0.5, 0.5),
        },
    );
    world.add_component(bg, make_global(Vec2::ZERO));

    world.set_component_enabled::<ParallaxLayer>(bg, false);
    parallax_offset_system(&mut world);
    assert!(world.get_component::<ParallaxOffset>(bg).is_none());
    world.set_component_enabled::<ParallaxLayer>(bg, true);

    parallax_offset_system(&mut world);

    let offset = world.get_component::<ParallaxOffset>(bg).map(|offset| *offset).unwrap();
    assert_eq!(offset.0, Vec2::new(5.0, 10.0));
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
    world.add_component(
        near,
        ParallaxLayer {
            scroll_factor: Vec2::splat(0.5),
        },
    );
    let far = world.spawn();
    world.add_component(
        far,
        ParallaxLayer {
            scroll_factor: Vec2::splat(0.25),
        },
    );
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
        world.get_component::<ParallaxOffset>(near).unwrap().0,
        Vec2::new(5.0, 0.0)
    );
    assert_eq!(
        world.get_component::<ParallaxOffset>(far).unwrap().0,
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
        world.get_component::<ParallaxOffset>(near).unwrap().0,
        Vec2::new(6.0, 0.0)
    );
    assert_eq!(
        world.get_component::<ParallaxOffset>(far).unwrap().0,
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
            .0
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
    world.add_component(
        bg,
        ParallaxLayer {
            scroll_factor: Vec2::new(0.5, 0.5),
        },
    );
    world.add_component(bg, make_global(Vec2::ZERO));

    parallax_offset_system(&mut world);

    let offset = world.get_component::<ParallaxOffset>(bg).map(|offset| *offset).unwrap();
    assert_eq!(offset.0, Vec2::new(50.0, 100.0));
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
    world.add_component(
        bg,
        ParallaxLayer {
            scroll_factor: Vec2::new(0.5, 0.5),
        },
    );
    world.add_component(bg, make_global(Vec2::ZERO));

    parallax_offset_system(&mut world);

    let scratch = world.get_resource::<ParallaxOffsetScratch>().unwrap();
    assert_eq!(scratch.targets.len(), 0);
    assert_eq!(scratch.targets.capacity(), original_capacity);
    let offset = world.get_component::<ParallaxOffset>(bg).map(|offset| *offset).unwrap();
    assert_eq!(offset.0, Vec2::new(5.0, 10.0));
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
    world.add_component(
        sprite,
        ParallaxLayer {
            scroll_factor: Vec2::splat(0.5),
        },
    );
    world.add_component(sprite, make_global(Vec2::ZERO));
    parallax_offset_system(&mut world);
    assert_eq!(
        world.get_component::<ParallaxOffset>(sprite).unwrap().0,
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
        world.get_component::<ParallaxOffset>(sprite).unwrap().0,
        Vec2::new(-5.0, 10.0)
    );
    assert_eq!(
        world.get_component::<WorldTransform2D>(sprite).unwrap().position(),
        Vec2::ZERO
    );
}

fn setup_parallax_render_world() -> (
    World,
    Entity,
    Entity,
    crate::gpu_table::SpriteGpuTable,
    crate::atlas_index::SpriteAtlasIndex,
    crate::atlas_index::SpriteNormalIndex,
) {
    use acacia_core::{AssetId, Rect};
    use acacia_ecs::RenderLayers;
    use acacia_gpu::GpuTextureId;
    use acacia_loader::Handle;

    use crate::camera2d::{PixelsPerUnit, ScreenSize};
    use crate::renderer::SpriteRenderer;
    use crate::sort::{IsometricSort, YSort};
    use crate::sprite_asset::{Sprite, SpriteAlphaEncoding, TextureAtlas};

    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.register_component::<SpriteRenderer>("SpriteRenderer");
    world.register_component::<ParallaxLayer>("ParallaxLayer");
    world.register_component::<ParallaxOffset>("ParallaxOffset");
    world.register_component::<RenderLayers>("RenderLayers");
    world.register_component::<YSort>("YSort");
    world.register_component::<IsometricSort>("IsometricSort");
    world.insert_resource(ScreenSize::new(1000, 1000));
    world.insert_resource(PixelsPerUnit(1.0));
    world.insert_resource(ParallaxOffsetScratch::default());

    let atlas = Handle::<TextureAtlas>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&atlas);
    acacia_loader::engine::handle_set_loaded(
        &atlas,
        TextureAtlas {
            gpu_texture: GpuTextureId::from_parts(1, 1),
            width: 64,
            height: 64,
            alpha_mode: SpriteAlphaEncoding::Premultiplied,
            ..Default::default()
        },
    );
    let sprite_asset = Handle::<Sprite>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&sprite_asset);
    acacia_loader::engine::handle_set_loaded(
        &sprite_asset,
        Sprite::from_atlas(
            atlas,
            Rect::from_min_max(Vec2::ZERO, Vec2::splat(32.0)),
            Vec2::ZERO,
            1.0,
        ),
    );

    let camera = world.spawn();
    world.add_component(camera, Camera2D::default());
    world.add_component(camera, make_global(Vec2::new(100.0, 200.0)));

    let entity = world.spawn();
    world.add_component(entity, SpriteRenderer::new(sprite_asset));
    world.add_component(entity, make_global(Vec2::new(10.0, 20.0)));
    world.add_component(
        entity,
        ParallaxLayer {
            scroll_factor: Vec2::splat(0.5),
        },
    );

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
        world.get_component::<ParallaxOffset>(entity).unwrap().0,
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

    // Still camera while active writes nothing.
    parallax_offset_system(&mut world);
    table.sync_cpu(&mut world, &mut atlases, &mut normals, false);
    assert_eq!(offsets_written(&world, &mut reader), 0);
    assert_eq!(table.dirty_slot_count(), 0);

    // Removing ParallaxLayer removes ParallaxOffset and restores unshifted sprite positions.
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

    // Still camera after removal writes nothing.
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

    // Re-enabling ParallaxLayer restores the offset across both paths.
    assert!(world.set_component_enabled::<ParallaxLayer>(entity, true));
    parallax_offset_system(&mut world);
    table.sync_cpu(&mut world, &mut atlases, &mut normals, false);
    assert_eq!(
        world.get_component::<ParallaxOffset>(entity).unwrap().0,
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

    // Removing ParallaxLayer when no Camera2D remains still clears stale ParallaxOffset.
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
            world.add_component(entity, ParallaxLayer { scroll_factor: factor });
            world.add_component(entity, make_global(Vec2::ZERO));
            (entity, expected)
        })
        .collect();

    parallax_offset_system(&mut world);

    for (entity, expected) in entities {
        assert_eq!(
            world.get_component::<ParallaxOffset>(entity).unwrap().0,
            expected,
        );
    }
}
