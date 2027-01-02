//! Integration test: LOD threshold selection and hysteresis.
//!
//! > Place three meshes at distances that cross LOD thresholds and assert that
//! > `LodLevel` components hold the expected level index for each entity, with
//! > hysteresis preventing oscillation when the camera sits exactly at a boundary.
//!
//! Pure-CPU test: the LOD selection system runs on the `World` without any GPU.

use acacia_core::engine::EntityBits;
use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{Aabb3D, AssetId, Entity, Vector3};
use acacia_ecs::{IntoSystem, System, World, WorldTransform3D};
use acacia_gpu::GpuTextureId;
use acacia_loader::Handle;
use acacia_mesh::Mesh;
use acacia_render::frame_target::{FrameTarget, FrameTargetKind};
use acacia_render3d::components::MeshFilter;
use acacia_render3d::visibility::VisibilityBitset3D;
use acacia_render3d::{Camera3D, CameraLens, ProjectionType};
use acacia_render3d::{LodConfig, LodCrossfade, LodIndex, lod_screen_size, lod_select_system};
use glam::{Quat, Vec3};

const VIEWPORT_HEIGHT: f32 = 1080.0;
const FOV_Y: f32 = std::f32::consts::FRAC_PI_2;
const LOD0_THRESHOLD: f32 = 256.0;
const LOD_RATIO: f32 = 0.5;

/// Build a unit-bounds mesh handle that the LOD system can interrogate.
fn make_unit_mesh_handle() -> Handle<Mesh> {
    let mesh = acacia_mesh::engine::mesh_from_data(acacia_mesh::engine::MeshData {
        bounds: Aabb3D::new(Vec3::NEG_ONE.to_script(), Vector3::ONE),
        ..Default::default()
    });
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, mesh);
    handle
}

/// Find the camera distance at which a unit-radius sphere has the target
/// screen size under our test camera. Inverts the formula
/// `screen = radius / (dist * tan(fov/2)) * viewport`.
fn distance_for_screen_size(target: f32) -> f32 {
    let radius = (3.0_f32).sqrt(); // bounding sphere of unit bounding box
    radius / (target * (FOV_Y * 0.5).tan() / VIEWPORT_HEIGHT)
}

fn make_world() -> World {
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    world.register_component::<MeshFilter>("MeshFilter");
    world.register_component::<LodIndex>("LodIndex");
    world.register_component::<LodCrossfade>("LodCrossfade");
    world.insert_resource(VisibilityBitset3D::new());
    world.insert_resource(LodConfig::default());
    // The LOD system reads viewport pixel height from the FrameTarget resource;
    // without one it now skips selection entirely. Match the VIEWPORT_HEIGHT
    // constant so the distance math in these tests remains accurate.
    world.insert_resource(FrameTarget::imported(
        FrameTargetKind::Swapchain,
        GpuTextureId::PLACEHOLDER,
        1920,
        VIEWPORT_HEIGHT as u32,
        acacia_rhi::TextureFormat::Rgba8UnormSrgb,
    ));
    world
}

fn spawn_camera(world: &mut World, position: Vec3) -> Entity {
    let camera = world.spawn();
    world.add_component(
        camera,
        Camera3D::default()
            .with_projection_type(ProjectionType::Perspective)
            .with_aspect(1.0)
            .unwrap()
            .with_lens(
                CameraLens::default()
                    .with_field_of_view(FOV_Y)
                    .with_near_clip(0.1)
                    .with_far_clip(100_000.0),
            )
            .unwrap()
            .with_priority(0),
    );
    world.add_component(
        camera,
        acacia_ecs::engine::world_transform_3d(position, Quat::IDENTITY, Vec3::ONE),
    );
    camera
}

/// A visible entity with `lod_meshes` LOD meshes, so levels `0..=lod_meshes`.
fn spawn_lod_entity(world: &mut World, position: Vec3, lod_meshes: usize) -> Entity {
    let mesh = make_unit_mesh_handle();
    let lods = (0..lod_meshes).map(|_| mesh.clone()).collect();
    let entity = world.spawn();
    world.add_component(
        entity,
        acacia_ecs::engine::world_transform_3d(position, Quat::IDENTITY, Vec3::ONE),
    );
    world.add_component(
        entity,
        acacia_render3d::engine::mesh_filter_with_lod_meshes(
            acacia_render3d::engine::mesh_filter_from_handle(mesh),
            lods,
        ),
    );
    world.resource_mut::<VisibilityBitset3D>().set(entity.index(), true);
    entity
}

fn run_lod_system(world: &mut World) {
    let mut system = lod_select_system.into_system();
    system.initialize(world);
    system.run(world);
    system.flush_commands(world);
}

#[test]
fn three_meshes_at_lod_threshold_crossings_get_expected_indices() {
    let mut world = make_world();
    spawn_camera(&mut world, Vec3::ZERO);

    let lod_meshes = 2;

    let close_size = LOD0_THRESHOLD * 4.0;
    let mid_size = (LOD0_THRESHOLD + LOD0_THRESHOLD * LOD_RATIO) * 0.5;
    let far_size = LOD0_THRESHOLD * LOD_RATIO * LOD_RATIO * 0.5;

    let close_dist = distance_for_screen_size(close_size);
    let mid_dist = distance_for_screen_size(mid_size);
    let far_dist = distance_for_screen_size(far_size);

    let close = spawn_lod_entity(&mut world, Vec3::new(0.0, 0.0, close_dist), lod_meshes);
    let mid = spawn_lod_entity(&mut world, Vec3::new(0.0, 0.0, mid_dist), lod_meshes);
    let far = spawn_lod_entity(&mut world, Vec3::new(0.0, 0.0, far_dist), lod_meshes);

    run_lod_system(&mut world);

    let close_lvl = world.get_component::<LodIndex>(close).unwrap().0;
    let mid_lvl = world.get_component::<LodIndex>(mid).unwrap().0;
    let far_lvl = world.get_component::<LodIndex>(far).unwrap().0;

    assert_eq!(close_lvl, 0, "closest mesh should select level 0");
    assert_eq!(mid_lvl, 1, "intermediate mesh should select level 1");
    assert_eq!(far_lvl, 2, "farthest mesh should select level 2");
}

#[test]
fn hysteresis_prevents_oscillation_at_lod_boundary() {
    // Place an entity exactly at the level-0 / level-1 boundary. With a
    // previously-recorded LOD of 1, a small wiggle below the band must not
    // pop the entity back to level 0; with a previously-recorded LOD of 0,
    // a small wiggle above the band must also not push it down to level 1.
    let mut world = make_world();
    spawn_camera(&mut world, Vec3::ZERO);

    let boundary_dist = distance_for_screen_size(LOD0_THRESHOLD);
    let radius = (3.0_f32).sqrt();
    let measured = lod_screen_size(radius, boundary_dist, FOV_Y, VIEWPORT_HEIGHT);
    assert!(
        (measured - LOD0_THRESHOLD).abs() < 1e-2,
        "sanity check: boundary distance should land on threshold (got {measured})"
    );

    let entity = spawn_lod_entity(&mut world, Vec3::new(0.0, 0.0, boundary_dist), 2);
    // First pass with no LodIndex stored (defaults to 0).
    run_lod_system(&mut world);
    let baseline = world.get_component::<LodIndex>(entity).unwrap().0;
    assert_eq!(
        baseline, 0,
        "entity at boundary with no prior LOD should stick to level 0"
    );

    // Pre-set the entity to level 1 and nudge the camera slightly toward it
    // (smaller distance, larger screen size). Because we are inside the
    // hysteresis band, the LOD must remain at 1.
    world.add_component(entity, LodIndex(1));
    let hysteresis = LodConfig::default().hysteresis_factor;
    let inside_band_size = LOD0_THRESHOLD * (1.0 + hysteresis * 0.5);
    let inside_band_dist = distance_for_screen_size(inside_band_size);
    let transform = *world.get_component::<WorldTransform3D>(entity).unwrap();
    let transform = acacia_ecs::engine::world_transform_3d(
        Vec3::new(0.0, 0.0, inside_band_dist),
        transform.rotation().to_glam(),
        transform.scale().to_glam(),
    );
    world.add_component(entity, transform);
    run_lod_system(&mut world);
    let after_nudge = world.get_component::<LodIndex>(entity).unwrap().0;
    assert_eq!(
        after_nudge, 1,
        "small nudge inside the hysteresis band must not flip from level 1 back to level 0"
    );

    // Reset to level 0 and nudge in the opposite direction (slightly below
    // the boundary, still inside the band).
    world.add_component(entity, LodIndex(0));
    let below_band_size = LOD0_THRESHOLD * (1.0 - hysteresis * 0.5);
    let below_band_dist = distance_for_screen_size(below_band_size);
    let transform = *world.get_component::<WorldTransform3D>(entity).unwrap();
    let transform = acacia_ecs::engine::world_transform_3d(
        Vec3::new(0.0, 0.0, below_band_dist),
        transform.rotation().to_glam(),
        transform.scale().to_glam(),
    );
    world.add_component(entity, transform);
    run_lod_system(&mut world);
    let after_below = world.get_component::<LodIndex>(entity).unwrap().0;
    assert_eq!(
        after_below, 0,
        "small nudge below the boundary must keep level 0 (hysteresis sticks)"
    );
}
