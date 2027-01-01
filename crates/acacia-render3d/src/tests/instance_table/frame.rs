//! What a record picks up when nothing writes a component of its entity:
//! through the PreRender systems that feed the instance table, and through
//! the table's sync alone.

use acacia_core::engine::ToScript;
use acacia_core::{Aabb3D, AssetId, Entity, Vector3};
use acacia_ecs::{ChangeReader, Component, ComponentTypeId, IntoSystem, System, World, WorldTransform3D};
use acacia_gpu::{GpuBufferId, GpuTextureId};
use acacia_loader::{AssetEvent, AssetServer, Handle};
use acacia_mesh::Mesh;
use acacia_render::frame_target::{FrameTarget, FrameTargetKind};
use glam::{Quat, Vec3};

use super::{at, spawn_mesh, table};
use crate::camera_lens::CameraLens;
use crate::camera3d::{Camera3D, Projection};
use crate::components::MeshFilter;
use crate::engine::{mesh_filter_from_handle, mesh_filter_set_handle, mesh_filter_with_lod_meshes};
use crate::gpu_mesh::MeshVertexOverrideStore;
use crate::instance_table::sync::entities_to_rebuild;
use crate::instance_table::{InstanceTable, sync_instance_table};
use crate::lod::{LodConfig, LodIndex, lod_bridge_system, lod_select_system};
use crate::skinned_mesh::SkinnedMeshRenderer;
use crate::systems::{frustum_cull_system, sync_referenced_mesh_assets};
use crate::visibility::{VisibilityBitset3D, render_bounding_sphere};

fn world() -> World {
    let mut world = super::world();
    world.register_component::<MeshFilter>("MeshFilter");
    world.register_component::<SkinnedMeshRenderer>("SkinnedMeshRenderer");
    world.register_component::<Camera3D>("Camera3D");
    world.register_event::<AssetEvent>();
    world.insert_resource(AssetServer::new());
    world.insert_resource(VisibilityBitset3D::new());
    world.insert_resource(LodConfig::default());
    world.insert_resource(MeshVertexOverrideStore::new());
    world
}

fn run<Params>(world: &mut World, system: impl IntoSystem<Params>) {
    let mut system = system.into_system();
    system.initialize(world);
    system.run(world);
    system.flush_commands(world);
}

/// The systems a record depends on, in the order the plugin schedules them,
/// after the frame's events arrive.
fn feed(world: &mut World) {
    world.swap_events();
    run(world, sync_referenced_mesh_assets);
    run(world, frustum_cull_system);
    run(world, lod_bridge_system);
    run(world, lod_select_system);
}

/// One frame: the systems that feed the table, then its sync.
fn frame(world: &mut World) {
    feed(world);
    sync_instance_table(world);
}

fn cube(min: f32, max: f32) -> Mesh {
    acacia_mesh::engine::mesh_from_data(acacia_mesh::engine::MeshData {
        positions: vec![[min; 3], [max; 3]],
        bounds: Aabb3D::new(Vector3::splat(min), Vector3::splat(max)),
        ..Default::default()
    })
}

fn loading() -> Handle<Mesh> {
    let handle = Handle::new(AssetId::new());
    assert!(acacia_loader::engine::handle_set_loading(&handle));
    handle
}

fn loaded(min: f32, max: f32) -> Handle<Mesh> {
    let handle = loading();
    assert!(acacia_loader::engine::handle_set_loaded(&handle, cube(min, max)));
    handle
}

fn spawn(world: &mut World, position: Vec3, filter: MeshFilter) -> Entity {
    let entity = spawn_mesh(world, at(position));
    world.insert(entity, filter);
    entity
}

fn sphere(world: &World, entity: Entity) -> ([f32; 3], f32) {
    let table = table(world);
    let record = table.record(table.slot_of(entity).expect("the entity holds a record"));
    (record.bounds_center, record.bounds_radius)
}

/// The sphere of a cube spanning `min..max` on every axis, at `position`.
fn cube_sphere(position: Vec3, min: f32, max: f32) -> ([f32; 3], f32) {
    let center = position + Vec3::splat((min + max) * 0.5);
    (center.to_array(), Vec3::splat((max - min) * 0.5).length())
}

#[test]
fn a_mesh_that_loads_after_its_record_was_built_gives_the_record_its_bounds() {
    let mut world = world();
    let mesh = loading();
    let plain = spawn(&mut world, Vec3::X, mesh_filter_from_handle(mesh.clone()));
    let skinned = spawn(&mut world, Vec3::Y, mesh_filter_from_handle(mesh.clone()));
    world.insert(skinned, SkinnedMeshRenderer::default());

    frame(&mut world);
    assert_eq!(
        sphere(&world, plain),
        ([1.0, 0.0, 0.0], 0.0),
        "an unloaded mesh has no extent"
    );
    assert_eq!(sphere(&world, skinned), ([0.0, 1.0, 0.0], 0.0));
    frame(&mut world);
    assert_eq!(sphere(&world, plain), ([1.0, 0.0, 0.0], 0.0), "still loading");

    assert!(acacia_loader::engine::handle_set_loaded(&mesh, cube(-1.0, 1.0)));
    frame(&mut world);
    assert_eq!(sphere(&world, plain), cube_sphere(Vec3::X, -1.0, 1.0));
    let (center, radius) = render_bounding_sphere(
        &mesh.get().unwrap().bounds(),
        &at(Vec3::Y),
        Some(&SkinnedMeshRenderer::default()),
    );
    assert_eq!(sphere(&world, skinned), (center.to_array(), radius));

    frame(&mut world);
    assert_eq!(sphere(&world, plain), cube_sphere(Vec3::X, -1.0, 1.0), "and keeps them");
}

#[test]
fn a_level_that_loads_after_its_record_was_built_replaces_the_primary_bounds() {
    let mut world = world();
    let level = loading();
    let entity = spawn(
        &mut world,
        Vec3::ZERO,
        mesh_filter_with_lod_meshes(mesh_filter_from_handle(loaded(-1.0, 1.0)), vec![level.clone()]),
    );
    world.insert(entity, LodIndex(1));

    frame(&mut world);
    assert_eq!(
        sphere(&world, entity),
        cube_sphere(Vec3::ZERO, -1.0, 1.0),
        "the primary mesh stands in for a level that has not loaded"
    );

    assert!(acacia_loader::engine::handle_set_loaded(&level, cube(0.0, 4.0)));
    frame(&mut world);
    assert_eq!(sphere(&world, entity), cube_sphere(Vec3::ZERO, 0.0, 4.0));
}

#[test]
fn a_reloaded_mesh_gives_every_record_that_reads_it_its_new_bounds() {
    let mut world = world();
    let mesh = loaded(-1.0, 1.0);
    let primary = spawn(&mut world, Vec3::ZERO, mesh_filter_from_handle(mesh.clone()));
    let level = spawn(
        &mut world,
        Vec3::X,
        mesh_filter_with_lod_meshes(mesh_filter_from_handle(loaded(-0.5, 0.5)), vec![mesh.clone()]),
    );
    world.insert(level, LodIndex(1));
    let other = spawn(&mut world, Vec3::Y, mesh_filter_from_handle(loaded(-3.0, 3.0)));
    frame(&mut world);
    assert_eq!(sphere(&world, primary), cube_sphere(Vec3::ZERO, -1.0, 1.0));
    assert_eq!(sphere(&world, level), cube_sphere(Vec3::X, -1.0, 1.0));

    assert!(acacia_loader::engine::handle_reload_with(&mesh, cube(-2.0, 2.0)));
    world.send_event(AssetEvent::Reloaded { id: mesh.id() });
    frame(&mut world);
    assert_eq!(sphere(&world, primary), cube_sphere(Vec3::ZERO, -2.0, 2.0));
    assert_eq!(sphere(&world, level), cube_sphere(Vec3::X, -2.0, 2.0));
    assert_eq!(sphere(&world, other), cube_sphere(Vec3::Y, -3.0, 3.0));
}

#[test]
fn a_removed_mesh_leaves_its_records_without_extent() {
    let mut world = world();
    let mesh = loaded(-1.0, 1.0);
    let entity = spawn(&mut world, Vec3::X, mesh_filter_from_handle(mesh.clone()));
    frame(&mut world);
    assert_eq!(sphere(&world, entity), cube_sphere(Vec3::X, -1.0, 1.0));

    assert!(acacia_loader::engine::handle_set_missing(&mesh));
    world.send_event(AssetEvent::Removed { id: mesh.id() });
    frame(&mut world);
    assert_eq!(sphere(&world, entity), ([1.0, 0.0, 0.0], 0.0));
}

#[test]
fn a_vertex_override_set_or_dropped_later_moves_the_record_between_bounds() {
    let mut world = world();
    let entity = spawn(
        &mut world,
        Vec3::ZERO,
        mesh_filter_with_lod_meshes(mesh_filter_from_handle(loaded(-1.0, 1.0)), vec![loaded(0.0, 4.0)]),
    );
    world.insert(entity, LodIndex(1));
    frame(&mut world);
    assert_eq!(
        sphere(&world, entity),
        cube_sphere(Vec3::ZERO, 0.0, 4.0),
        "the level's mesh"
    );

    world
        .resource_mut::<MeshVertexOverrideStore>()
        .insert(entity, GpuBufferId::PLACEHOLDER);
    frame(&mut world);
    assert_eq!(
        sphere(&world, entity),
        cube_sphere(Vec3::ZERO, -1.0, 1.0),
        "an override draws the primary mesh"
    );

    world.resource_mut::<MeshVertexOverrideStore>().remove(entity);
    frame(&mut world);
    assert_eq!(sphere(&world, entity), cube_sphere(Vec3::ZERO, 0.0, 4.0));
}

#[test]
fn a_level_selected_for_a_still_entity_reaches_its_record() {
    let mut world = world();
    world.insert_resource(FrameTarget::imported(
        FrameTargetKind::Swapchain,
        GpuTextureId::PLACEHOLDER,
        1000,
        1000,
        acacia_rhi::TextureFormat::Rgba8UnormSrgb,
    ));
    let camera = world.spawn();
    world.insert(
        camera,
        Camera3D {
            projection: Projection {
                aspect: 1.0,
                ..Projection::default()
            },
            lens: CameraLens::default()
                .with_field_of_view(std::f32::consts::FRAC_PI_2)
                .with_near_clip(0.1)
                .with_far_clip(100_000.0),
            ..Default::default()
        },
    );
    world.insert(camera, at(Vec3::ZERO));
    let position = Vec3::new(0.0, 0.0, 5.0);
    let entity = spawn(
        &mut world,
        position,
        mesh_filter_with_lod_meshes(mesh_filter_from_handle(loaded(-1.0, 1.0)), vec![loaded(0.0, 0.5)]),
    );

    frame(&mut world);
    {
        let table = table(&world);
        assert_eq!(table.record(table.slot_of(entity).unwrap()).lod_level, 0);
    }
    assert_eq!(sphere(&world, entity), cube_sphere(position, -1.0, 1.0));

    // Only the camera moves: the entity's own components stay as they are.
    *world.get_component_mut::<WorldTransform3D>(camera).unwrap() =
        acacia_ecs::engine::world_transform_3d(Vec3::new(0.0, 0.0, -2000.0), Quat::IDENTITY, Vec3::ONE);
    frame(&mut world);
    {
        let table = table(&world);
        assert_eq!(table.record(table.slot_of(entity).unwrap()).lod_level, 1);
    }
    assert_eq!(sphere(&world, entity), cube_sphere(position, 0.0, 0.5));
}

#[test]
fn a_replaced_mesh_handle_reaches_the_record() {
    let mut world = world();
    let entity = spawn(&mut world, Vec3::ZERO, mesh_filter_from_handle(loaded(-1.0, 1.0)));
    frame(&mut world);
    assert_eq!(sphere(&world, entity), cube_sphere(Vec3::ZERO, -1.0, 1.0));

    mesh_filter_set_handle(
        &mut world.get_component_mut::<MeshFilter>(entity).unwrap(),
        loaded(-2.0, 2.0),
    );
    frame(&mut world);
    assert_eq!(sphere(&world, entity), cube_sphere(Vec3::ZERO, -2.0, 2.0));
}

/// The table's sync alone, after the frame's events arrive: no system before
/// it runs, so nothing writes a component.
fn sync(world: &mut World) {
    world.swap_events();
    sync_instance_table(world);
}

/// The entities the next sync would build again. It takes them from the
/// table as that sync would, so a test asks last.
fn rebuilds(world: &mut World) -> Vec<Entity> {
    let mut table = world
        .remove_resource::<InstanceTable>()
        .expect("the world holds a table");
    let read = world.change_read(&table.reader);
    let entities = entities_to_rebuild(&mut table, world, read);
    world.insert_resource(table);
    entities
}

#[test]
fn the_sync_alone_builds_a_record_again_until_the_mesh_it_selects_loads() {
    let mut world = world();
    let mesh = loading();
    let level = loading();
    let plain = spawn(&mut world, Vec3::X, mesh_filter_from_handle(mesh.clone()));
    let skinned = spawn(&mut world, Vec3::Y, mesh_filter_from_handle(mesh.clone()));
    world.insert(skinned, SkinnedMeshRenderer::default());
    let coarse = spawn(
        &mut world,
        Vec3::Z,
        mesh_filter_with_lod_meshes(mesh_filter_from_handle(loaded(-1.0, 1.0)), vec![level.clone()]),
    );
    world.insert(coarse, LodIndex(1));
    spawn(&mut world, Vec3::ZERO, mesh_filter_from_handle(loaded(-3.0, 3.0)));

    sync(&mut world);
    sync(&mut world);
    assert_eq!(sphere(&world, plain), ([1.0, 0.0, 0.0], 0.0));
    assert_eq!(sphere(&world, skinned), ([0.0, 1.0, 0.0], 0.0));
    assert_eq!(sphere(&world, coarse), cube_sphere(Vec3::Z, -1.0, 1.0));
    assert_eq!(
        table(&world).unloaded,
        [plain, skinned, coarse],
        "only the records that wait for a mesh are built again"
    );

    assert!(acacia_loader::engine::handle_set_loaded(&mesh, cube(-1.0, 1.0)));
    assert!(acacia_loader::engine::handle_set_loaded(&level, cube(0.0, 4.0)));
    sync(&mut world);
    assert_eq!(sphere(&world, plain), cube_sphere(Vec3::X, -1.0, 1.0));
    let (center, radius) = render_bounding_sphere(
        &mesh.get().unwrap().bounds(),
        &at(Vec3::Y),
        Some(&SkinnedMeshRenderer::default()),
    );
    assert_eq!(sphere(&world, skinned), (center.to_array(), radius));
    assert_eq!(sphere(&world, coarse), cube_sphere(Vec3::Z, 0.0, 4.0));
    assert_eq!(rebuilds(&mut world), Vec::<Entity>::new(), "none waits any longer");
}

#[test]
fn the_sync_alone_follows_the_events_that_reload_unload_and_remove_a_mesh() {
    let events: [fn(AssetId) -> AssetEvent; 3] = [
        |id| AssetEvent::Reloaded { id },
        |id| AssetEvent::Unloaded { id },
        |id| AssetEvent::Removed { id },
    ];
    for (kind, event) in events.into_iter().enumerate() {
        let mut world = world();
        let mesh = loaded(-1.0, 1.0);
        let primary = spawn(&mut world, Vec3::ZERO, mesh_filter_from_handle(mesh.clone()));
        let level = spawn(
            &mut world,
            Vec3::X,
            mesh_filter_with_lod_meshes(mesh_filter_from_handle(loaded(-0.5, 0.5)), vec![mesh.clone()]),
        );
        world.insert(level, LodIndex(1));
        let other = spawn(&mut world, Vec3::Y, mesh_filter_from_handle(loaded(-3.0, 3.0)));
        sync(&mut world);

        assert!(acacia_loader::engine::handle_reload_with(&mesh, cube(-2.0, 2.0)));
        world.send_event(event(mesh.id()));
        sync(&mut world);
        assert_eq!(
            sphere(&world, primary),
            cube_sphere(Vec3::ZERO, -2.0, 2.0),
            "event kind {kind}"
        );
        assert_eq!(
            sphere(&world, level),
            cube_sphere(Vec3::X, -2.0, 2.0),
            "event kind {kind}"
        );
        assert_eq!(sphere(&world, other), cube_sphere(Vec3::Y, -3.0, 3.0));

        world.send_event(event(mesh.id()));
        world.swap_events();
        assert_eq!(
            rebuilds(&mut world),
            [primary, level],
            "only the readers of the mesh, kind {kind}"
        );
    }
}

#[test]
fn an_event_that_leaves_every_payload_in_place_builds_no_record_again() {
    let mut world = world();
    let mesh = loaded(-1.0, 1.0);
    spawn(&mut world, Vec3::ZERO, mesh_filter_from_handle(mesh.clone()));
    sync(&mut world);

    world.send_event(AssetEvent::Loaded {
        id: mesh.id(),
        type_id: acacia_core::AssetTypeId::of::<Mesh>(),
    });
    world.send_event(AssetEvent::Reloaded { id: AssetId::new() });
    world.swap_events();
    assert_eq!(rebuilds(&mut world), Vec::<Entity>::new());
}

#[test]
fn the_sync_alone_follows_a_vertex_override_set_dropped_or_gone_with_its_store() {
    let mut world = world();
    let entity = spawn(
        &mut world,
        Vec3::ZERO,
        mesh_filter_with_lod_meshes(mesh_filter_from_handle(loaded(-1.0, 1.0)), vec![loaded(0.0, 4.0)]),
    );
    world.insert(entity, LodIndex(1));
    let level = cube_sphere(Vec3::ZERO, 0.0, 4.0);
    let primary = cube_sphere(Vec3::ZERO, -1.0, 1.0);
    sync(&mut world);
    assert_eq!(sphere(&world, entity), level);

    world
        .resource_mut::<MeshVertexOverrideStore>()
        .insert(entity, GpuBufferId::PLACEHOLDER);
    sync(&mut world);
    assert_eq!(sphere(&world, entity), primary);
    world.swap_events();
    assert_eq!(
        rebuilds(&mut world),
        Vec::<Entity>::new(),
        "an override that stays builds nothing again"
    );

    world.resource_mut::<MeshVertexOverrideStore>().remove(entity);
    sync(&mut world);
    assert_eq!(sphere(&world, entity), level);

    world
        .resource_mut::<MeshVertexOverrideStore>()
        .insert(entity, GpuBufferId::PLACEHOLDER);
    sync(&mut world);
    assert_eq!(sphere(&world, entity), primary);
    assert!(world.remove_resource::<MeshVertexOverrideStore>().is_some());
    sync(&mut world);
    assert_eq!(sphere(&world, entity), level);
}

#[test]
fn a_still_scene_gives_the_sync_alone_nothing_to_build_again() {
    let mut world = world();
    spawn(&mut world, Vec3::ZERO, mesh_filter_from_handle(loaded(-1.0, 1.0)));
    let coarse = spawn(
        &mut world,
        Vec3::X,
        mesh_filter_with_lod_meshes(mesh_filter_from_handle(loaded(-1.0, 1.0)), vec![loaded(0.0, 4.0)]),
    );
    world.insert(coarse, LodIndex(1));
    let skinned = spawn(&mut world, Vec3::Y, mesh_filter_from_handle(loaded(-1.0, 1.0)));
    world.insert(skinned, SkinnedMeshRenderer::default());
    sync(&mut world);

    world.swap_events();
    assert_eq!(rebuilds(&mut world), Vec::<Entity>::new());
}

/// The entities with a `T` added or written since `reader` last looked.
fn written<T: Component>(world: &World, reader: &mut ChangeReader) -> Vec<Entity> {
    let read = world.change_read(reader);
    let entities = world
        .iter_component_changes_by_id(ComponentTypeId::of::<T>(), read)
        .map(|change| change.entity)
        .collect();
    reader.advance_to(read.through());
    entities
}

/// A loaded mesh spanning `-1..1` that names one coarser level, as an
/// imported mesh does: the level's geometry is a subasset of its own.
fn with_level_reference() -> Handle<Mesh> {
    let handle = loading();
    let mesh = acacia_mesh::engine::mesh_from_data(acacia_mesh::engine::MeshData {
        positions: vec![[-1.0; 3], [1.0; 3]],
        bounds: Aabb3D::new(Vec3::NEG_ONE.to_script(), Vector3::ONE),
        lods: vec![acacia_mesh::LodLevel {
            mesh: acacia_mesh::engine::mesh_from_data(acacia_mesh::engine::MeshData::default()),
            screen_threshold: 0.25,
            source_vertices: Vec::new(),
        }],
        ..Default::default()
    });
    assert!(acacia_loader::engine::handle_set_loaded(&handle, mesh));
    handle
}

#[test]
fn a_mesh_filter_is_written_only_in_the_frame_that_assigns_it_a_handle() {
    let mut world = world();
    spawn(&mut world, Vec3::ZERO, mesh_filter_from_handle(loaded(-1.0, 1.0)));
    spawn(&mut world, Vec3::X, mesh_filter_from_handle(loading()));
    let levelled = spawn(&mut world, Vec3::Y, mesh_filter_from_handle(with_level_reference()));
    let mut reader = ChangeReader::from_start();
    assert_eq!(
        written::<MeshFilter>(&world, &mut reader).len(),
        3,
        "every filter was added"
    );

    frame(&mut world);
    assert_eq!(
        written::<MeshFilter>(&world, &mut reader),
        [levelled],
        "the bridge gives this one its level handle"
    );
    assert_eq!(world.get_component::<MeshFilter>(levelled).unwrap().lod_meshes.len(), 1);

    frame(&mut world);
    assert_eq!(written::<MeshFilter>(&world, &mut reader), Vec::<Entity>::new());
}

#[test]
fn a_frame_that_changes_nothing_gives_the_sync_no_record_to_build_again() {
    let mut world = world();
    world.insert_resource(FrameTarget::imported(
        FrameTargetKind::Swapchain,
        GpuTextureId::PLACEHOLDER,
        1000,
        1000,
        acacia_rhi::TextureFormat::Rgba8UnormSrgb,
    ));
    let camera = world.spawn();
    world.insert(
        camera,
        Camera3D {
            projection: Projection {
                aspect: 1.0,
                ..Projection::default()
            },
            lens: CameraLens::default()
                .with_field_of_view(std::f32::consts::FRAC_PI_2)
                .with_near_clip(0.1)
                .with_far_clip(100_000.0),
            ..Default::default()
        },
    );
    world.insert(camera, at(Vec3::new(0.0, 0.0, -2000.0)));
    let coarse = spawn(
        &mut world,
        Vec3::new(0.0, 0.0, 5.0),
        mesh_filter_with_lod_meshes(mesh_filter_from_handle(loaded(-1.0, 1.0)), vec![loaded(0.0, 0.5)]),
    );
    spawn(
        &mut world,
        Vec3::new(2.0, 0.0, 5.0),
        mesh_filter_from_handle(loaded(-1.0, 1.0)),
    );
    let skinned = spawn(
        &mut world,
        Vec3::new(-2.0, 0.0, 5.0),
        mesh_filter_from_handle(loaded(-1.0, 1.0)),
    );
    world.insert(skinned, SkinnedMeshRenderer::default());

    frame(&mut world);
    frame(&mut world);
    {
        let table = table(&world);
        assert_eq!(
            table.record(table.slot_of(coarse).unwrap()).lod_level,
            1,
            "the scene draws a selected level"
        );
    }

    feed(&mut world);
    assert_eq!(rebuilds(&mut world), Vec::<Entity>::new());
}

#[test]
fn receive_shadows_runtime_toggle_updates_primary_and_crossfade_slots() {
    use crate::MeshRenderer;
    use crate::instance_buffer::{INSTANCE_FLAG_NO_RECEIVE_SHADOWS, instance_low_flags};
    use crate::lod::LodCrossfade;

    let mut world = world();
    let entity = spawn(&mut world, Vec3::ZERO, mesh_filter_from_handle(loaded(-1.0, 1.0)));
    world.insert(entity, LodCrossfade(0.4));
    sync(&mut world);

    let primary_slot = table(&world).slot_of(entity).expect("primary slot");
    let crossfade_slot = world
        .resource_mut::<InstanceTable>()
        .set_crossfade(entity, 0.4)
        .expect("crossfade slot");
    assert_eq!(instance_low_flags(table(&world).record(primary_slot).flags), 0);
    assert_eq!(instance_low_flags(table(&world).record(crossfade_slot).flags), 0);

    // Disable receive_shadows at runtime while crossfading: both primary and
    // crossfade records must pick up INSTANCE_FLAG_NO_RECEIVE_SHADOWS.
    world
        .get_component_mut::<MeshRenderer>(entity)
        .unwrap()
        .set_receive_shadows(false);
    sync(&mut world);
    assert_eq!(
        instance_low_flags(table(&world).record(primary_slot).flags),
        INSTANCE_FLAG_NO_RECEIVE_SHADOWS
    );
    assert_eq!(
        instance_low_flags(table(&world).record(crossfade_slot).flags),
        INSTANCE_FLAG_NO_RECEIVE_SHADOWS
    );

    // Re-enable receive_shadows at runtime: both slots clear the bit.
    world
        .get_component_mut::<MeshRenderer>(entity)
        .unwrap()
        .set_receive_shadows(true);
    sync(&mut world);
    assert_eq!(instance_low_flags(table(&world).record(primary_slot).flags), 0);
    assert_eq!(instance_low_flags(table(&world).record(crossfade_slot).flags), 0);
}
