/// Build a world preconfigured for the LOD system: every component the
/// system queries is registered and the resources it reads are inserted
/// with sensible defaults.
#[cfg(test)]
fn make_lod_world() -> acacia_ecs::World {
    use crate::camera3d::Camera3D;
    use crate::components::MeshFilter;
    use crate::visibility::VisibilityBitset3D;

    let mut world = acacia_ecs::World::new();
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    world.register_component::<MeshFilter>("MeshFilter");
    world.register_component::<LodIndex>("LodIndex");
    world.register_component::<LodCrossfade>("LodCrossfade");
    world.insert_resource(VisibilityBitset3D::new());
    world.insert_resource(LodConfig::default());
    world
}

/// Build a mesh handle with the given AABB and immediately mark it loaded.
#[cfg(test)]
fn make_mesh_handle_with_bounds(min: [f32; 3], max: [f32; 3]) -> acacia_loader::Handle<acacia_mesh::Mesh> {
    use acacia_core::{Aabb3D, AssetId};
    use acacia_loader::Handle;

    let mesh = acacia_mesh::engine::mesh_from_data(acacia_mesh::engine::MeshData {
        bounds: Aabb3D::new(Vector3::from_array(min), Vector3::from_array(max)),
        ..Default::default()
    });
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, mesh);
    handle
}

/// A reference-only LOD level, as mesh decode produces for imported meshes:
/// no geometry, only the coverage threshold.
#[cfg(test)]
fn reference_level(threshold: f32) -> acacia_mesh::LodLevel {
    use acacia_mesh::LodLevel;

    LodLevel {
        mesh: acacia_mesh::engine::mesh_from_data(acacia_mesh::engine::MeshData::default()),
        screen_threshold: threshold,
        source_vertices: Vec::new(),
    }
}

/// Build a loaded unit-bounds mesh handle whose LOD table carries
/// `thresholds`, one reference level per entry.
#[cfg(test)]
fn make_unit_mesh_handle_with_thresholds(thresholds: &[f32]) -> acacia_loader::Handle<acacia_mesh::Mesh> {
    use acacia_core::{Aabb3D, AssetId};
    use acacia_loader::Handle;

    let mesh = acacia_mesh::engine::mesh_from_data(acacia_mesh::engine::MeshData {
        bounds: Aabb3D::new(glam::Vec3::NEG_ONE.to_script(), Vector3::ONE),
        lods: thresholds.iter().copied().map(reference_level).collect(),
        ..Default::default()
    });
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, mesh);
    handle
}

/// Spawn a perspective camera with the test FOV at the origin.
#[cfg(test)]
fn spawn_test_camera(world: &mut acacia_ecs::World) -> acacia_core::Entity {
    use crate::camera3d::{Camera3D, Projection};
    use crate::camera_lens::CameraLens;
    use glam::{Quat, Vec3};

    let camera = world.spawn();
    world.add_component(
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
            priority: 0,
            ..Default::default()
        },
    );
    world.add_component(
        camera,
        acacia_ecs::engine::world_transform_3d(Vec3::ZERO, Quat::IDENTITY, Vec3::ONE),
    );
    camera
}

/// Spawn a visible LOD entity at the given position, with `lod_meshes`
/// LOD meshes all pointing at the same `mesh` handle, so levels
/// `0..=lod_meshes`.
#[cfg(test)]
fn spawn_visible_lod_entity(
    world: &mut acacia_ecs::World,
    position: glam::Vec3,
    mesh: acacia_loader::Handle<acacia_mesh::Mesh>,
    lod_meshes: usize,
) -> acacia_core::Entity {
    use crate::components::MeshFilter;
    use crate::visibility::VisibilityBitset3D;
    use glam::{Quat, Vec3};

    let lods = (0..lod_meshes).map(|_| mesh.clone()).collect();
    let entity = world.spawn();
    world.add_component(
        entity,
        acacia_ecs::engine::world_transform_3d(position, Quat::IDENTITY, Vec3::ONE),
    );
    world.add_component(
        entity,
        MeshFilter {
            mesh,
            runtime_mesh: None,
            lod_meshes: lods,
        },
    );
    world.resource_mut::<VisibilityBitset3D>().set(entity.index(), true);
    entity
}

/// Run the LOD selection system once against `world`.
#[cfg(test)]
fn run_lod_select(world: &mut acacia_ecs::World) {
    use acacia_ecs::{IntoSystem, System};

    let mut system = lod_select_system.into_system();
    system.initialize(world);
    system.run(world);
    system.flush_commands(world);
}

/// Insert a [`FrameTarget`] resource representing a swap-chain of the
/// requested pixel size.
#[cfg(test)]
fn insert_frame_target(world: &mut acacia_ecs::World, width: u32, height: u32) {
    use acacia_gpu::GpuTextureId;
    use acacia_render::frame_target::{FrameTarget, FrameTargetKind};

    world.insert_resource(FrameTarget::imported(
        FrameTargetKind::Swapchain,
        GpuTextureId::PLACEHOLDER,
        width,
        height,
        acacia_rhi::TextureFormat::Rgba8UnormSrgb,
    ));
}

#[test]
fn lod_select_uses_mesh_bounds_radius() {
    // Two entities at the SAME distance with the SAME camera and viewport
    // should land on different LOD levels when their bounding spheres
    // differ. We pick a distance that puts a small (sqrt(3)) sphere into
    // level 2 and a large (sqrt(75) ~ 8.66) sphere into level 0.
    use glam::Vec3;

    let mut world = make_lod_world();
    insert_frame_target(&mut world, 1920, 1080);
    spawn_test_camera(&mut world);

    // FOV pi/2, viewport 1080: projected pixel height ~= radius/distance * 1080.
    // At distance 50, small radius sqrt(3) ~= 1.732 -> ~37.4px -> level 2
    // (below LOD0_SCREEN_THRESHOLD * 0.25 = 64). Large radius sqrt(75) ~=
    // 8.66 -> ~187px -> level 1 with default hysteresis.
    let small_mesh = make_mesh_handle_with_bounds([-1.0, -1.0, -1.0], [1.0, 1.0, 1.0]);
    let large_mesh = make_mesh_handle_with_bounds([-5.0, -5.0, -5.0], [5.0, 5.0, 5.0]);

    let small = spawn_visible_lod_entity(&mut world, Vec3::new(0.0, 0.0, -50.0), small_mesh, 2);
    let large = spawn_visible_lod_entity(&mut world, Vec3::new(0.0, 0.0, -50.0), large_mesh, 2);

    run_lod_select(&mut world);

    let small_lvl = world
        .get_component::<LodIndex>(small)
        .expect("small entity should have LodIndex")
        .0;
    let large_lvl = world
        .get_component::<LodIndex>(large)
        .expect("large entity should have LodIndex")
        .0;

    assert!(
        small_lvl > large_lvl,
        "smaller bounding sphere should select a coarser LOD level: \
             small={small_lvl}, large={large_lvl}"
    );
}

#[test]
fn lod_select_uses_camera_viewport_height() {
    // Same entity, same distance, same camera projection, different
    // viewport pixel heights: the 720p target must produce smaller screen
    // sizes than the 1080p target and therefore a coarser (higher) LOD
    // level for at least one configuration.
    use glam::Vec3;

    // Pick a distance that lands the entity *just above* the
    // level-1/level-2 boundary at 1080p (with the default hysteresis
    // factor of 5%). At 720p the same entity drops below that boundary
    // and selects level 2.
    //
    // Math sketch: fov pi/2 -> tan(fov/2)=1, so projected screen size is
    // radius/distance * viewport. With unit-bounds mesh radius sqrt(3),
    // distance 12.0 gives ~150 px @ 1080p (above the 128 px L1/L2 limit
    // with hysteresis) and ~100 px @ 720p (below the limit).
    let position = Vec3::new(0.0, 0.0, -12.0);

    let mut world_1080 = make_lod_world();
    insert_frame_target(&mut world_1080, 1920, 1080);
    spawn_test_camera(&mut world_1080);
    let mesh_1080 = make_mesh_handle_with_bounds([-1.0, -1.0, -1.0], [1.0, 1.0, 1.0]);
    let entity_1080 = spawn_visible_lod_entity(&mut world_1080, position, mesh_1080, 2);
    run_lod_select(&mut world_1080);
    let lvl_1080 = world_1080
        .get_component::<LodIndex>(entity_1080)
        .expect("1080p entity should have LodIndex")
        .0;

    let mut world_720 = make_lod_world();
    insert_frame_target(&mut world_720, 1280, 720);
    spawn_test_camera(&mut world_720);
    let mesh_720 = make_mesh_handle_with_bounds([-1.0, -1.0, -1.0], [1.0, 1.0, 1.0]);
    let entity_720 = spawn_visible_lod_entity(&mut world_720, position, mesh_720, 2);
    run_lod_select(&mut world_720);
    let lvl_720 = world_720
        .get_component::<LodIndex>(entity_720)
        .expect("720p entity should have LodIndex")
        .0;

    assert!(
        lvl_720 > lvl_1080,
        "smaller viewport must select a coarser LOD level for the same \
             entity at the same distance: lvl_720={lvl_720}, lvl_1080={lvl_1080}"
    );
}

#[test]
fn lod_select_skips_entities_whose_mesh_is_not_yet_loaded() {
    // When the primary mesh handle hasn't finished loading we have no
    // real bounds to compute a screen size from. Rather than fall back
    // to a fake radius and risk a one-frame pop, the system should skip
    // the entity entirely (no LodIndex / LodCrossfade written).
    use crate::components::MeshFilter;
    use crate::visibility::VisibilityBitset3D;
    use acacia_core::AssetId;
    use acacia_loader::Handle;
    use acacia_mesh::Mesh;
    use glam::{Quat, Vec3};

    let mut world = make_lod_world();
    insert_frame_target(&mut world, 1920, 1080);
    spawn_test_camera(&mut world);

    // Construct a handle that's still loading (no asset attached).
    let loading_handle: Handle<Mesh> = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&loading_handle);
    let lods = (0..3).map(|_| loading_handle.clone()).collect();

    let entity = world.spawn();
    world.add_component(
        entity,
        acacia_ecs::engine::world_transform_3d(Vec3::new(0.0, 0.0, -50.0), Quat::IDENTITY, Vec3::ONE),
    );
    world.add_component(
        entity,
        MeshFilter {
            mesh: loading_handle,
            runtime_mesh: None,
            lod_meshes: lods,
        },
    );
    world.resource_mut::<VisibilityBitset3D>().set(entity.index(), true);

    run_lod_select(&mut world);

    assert!(
        world.get_component::<LodIndex>(entity).is_none(),
        "entity with not-yet-loaded mesh must not receive a LodIndex"
    );
    assert!(
        world.get_component::<LodCrossfade>(entity).is_none(),
        "entity with not-yet-loaded mesh must not receive a LodCrossfade"
    );
}

#[test]
fn lod_bridge_populates_lod_meshes_with_deterministic_handles() {
    // A loaded base mesh carrying N reference-only LOD levels (as produced
    // by ACM4 decode) must drive the bridge to fill `lod_meshes` with N
    // handles whose ids match the deterministic subasset derivation the
    // importer used.
    use crate::components::MeshFilter;
    use acacia_core::{Aabb3D, AssetId};
    use acacia_ecs::{IntoSystem, System, World};
    use acacia_loader::Handle;
    use acacia_mesh::Mesh;

    // Base mesh with three reference-only LOD levels, marked loaded.
    let base_id = AssetId::new();
    let base_mesh = acacia_mesh::engine::mesh_from_data(acacia_mesh::engine::MeshData {
        positions: vec![[0.0, 0.0, 0.0]],
        indices: vec![0],
        bounds: Aabb3D::new(glam::Vec3::NEG_ONE.to_script(), Vector3::ONE),
        lods: vec![reference_level(0.4), reference_level(0.15), reference_level(0.05)],
        ..Default::default()
    });
    let base_handle: Handle<Mesh> = Handle::new(base_id);
    acacia_loader::engine::handle_set_loading(&base_handle);
    acacia_loader::engine::handle_set_loaded(&base_handle, base_mesh);

    let mut world = World::new();
    world.register_component::<MeshFilter>("MeshFilter");
    let entity = world.spawn();
    world.add_component(
        entity,
        MeshFilter::from_asset_handle(base_handle),
    );

    let mut system = lod_bridge_system.into_system();
    system.initialize(&mut world);
    system.run(&mut world);
    system.flush_commands(&mut world);

    let filter = world.get_component::<MeshFilter>(entity).expect("MeshFilter present");
    assert_eq!(
        filter.lod_meshes.len(),
        3,
        "bridge must add one handle per base LOD reference"
    );
    for (i, handle) in filter.lod_meshes.iter().enumerate() {
        let fragment = format!("lod/{i}");
        assert_eq!(
            handle.id(),
            AssetId::subasset(base_id, &fragment),
            "LOD handle {i} must match the deterministic subasset id"
        );
    }

    // Idempotent: a second run must not alter the already-wired handles.
    let before: Vec<AssetId> = filter.lod_meshes.iter().map(|h| h.id()).collect();
    drop(filter);
    let mut system = lod_bridge_system.into_system();
    system.initialize(&mut world);
    system.run(&mut world);
    system.flush_commands(&mut world);
    let after: Vec<AssetId> = world
        .get_component::<MeshFilter>(entity)
        .expect("MeshFilter present")
        .lod_meshes
        .iter()
        .map(|h| h.id())
        .collect();
    assert_eq!(before, after, "bridge must be idempotent");
}

#[test]
fn lod_bridge_skips_unloaded_or_lodless_base() {
    // The bridge must leave `lod_meshes` empty when the base mesh has not
    // loaded yet, and when a loaded base mesh carries no LOD references.
    use crate::components::MeshFilter;
    use acacia_core::AssetId;
    use acacia_ecs::{IntoSystem, System, World};
    use acacia_loader::Handle;
    use acacia_mesh::Mesh;

    let mut world = World::new();
    world.register_component::<MeshFilter>("MeshFilter");

    // Entity A: base handle still loading (no asset attached).
    let loading: Handle<Mesh> = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&loading);
    let entity_loading = world.spawn();
    world.add_component(
        entity_loading,
        MeshFilter::from_asset_handle(loading),
    );

    // Entity B: loaded base mesh with NO LOD references.
    let no_lods = acacia_mesh::engine::mesh_from_data(acacia_mesh::engine::MeshData {
        positions: vec![[0.0, 0.0, 0.0]],
        indices: vec![0],
        ..Default::default()
    });
    let loaded: Handle<Mesh> = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&loaded);
    acacia_loader::engine::handle_set_loaded(&loaded, no_lods);
    let entity_no_lods = world.spawn();
    world.add_component(
        entity_no_lods,
        MeshFilter::from_asset_handle(loaded),
    );

    let mut system = lod_bridge_system.into_system();
    system.initialize(&mut world);
    system.run(&mut world);
    system.flush_commands(&mut world);

    assert!(
        world
            .get_component::<MeshFilter>(entity_loading)
            .unwrap()
            .lod_meshes
            .is_empty(),
        "unloaded base must not get LOD handles"
    );
    assert!(
        world
            .get_component::<MeshFilter>(entity_no_lods)
            .unwrap()
            .lod_meshes
            .is_empty(),
        "base with no LOD references must not get LOD handles"
    );
}

#[test]
fn lod_select_skips_when_no_frame_target() {
    // Headless harnesses and bare ECS worlds may legitimately omit the
    // FrameTarget resource (no swap chain attached). Without a real pixel
    // viewport we cannot compute a meaningful screen-space radius, so the
    // system must skip the frame entirely rather than guess at a stand-in
    // viewport height. The visible LOD entity should NOT receive a
    // LodIndex or LodCrossfade write.
    use glam::Vec3;

    let mut world = make_lod_world();
    spawn_test_camera(&mut world);
    let mesh = make_mesh_handle_with_bounds([-1.0, -1.0, -1.0], [1.0, 1.0, 1.0]);
    let entity = spawn_visible_lod_entity(&mut world, Vec3::new(0.0, 0.0, -50.0), mesh, 2);

    // Deliberately do NOT insert a FrameTarget resource.
    run_lod_select(&mut world);

    assert!(
        world.get_component::<LodIndex>(entity).is_none(),
        "no FrameTarget: LodIndex must not be written for the visible entity"
    );
    assert!(
        world.get_component::<LodCrossfade>(entity).is_none(),
        "no FrameTarget: LodCrossfade must not be written for the visible entity"
    );
}

/// Run LOD selection on a 1080p target for one unit-bounds entity at
/// `distance` with `lod_meshes` LOD meshes, whose mesh carries `thresholds`,
/// and return the written `(LodIndex, LodCrossfade)`.
///
/// With the test camera's FOV of pi/2 the entity covers
/// `sqrt(3) / distance` of the viewport height, `sqrt(3) * 1080 / distance`
/// pixels.
#[cfg(test)]
fn select_unit_mesh_lod(thresholds: &[f32], lod_meshes: usize, distance: f32) -> (u8, f32) {
    let mut world = make_lod_world();
    insert_frame_target(&mut world, 1920, 1080);
    spawn_test_camera(&mut world);
    let mesh = make_unit_mesh_handle_with_thresholds(thresholds);
    let entity = spawn_visible_lod_entity(&mut world, glam::Vec3::new(0.0, 0.0, -distance), mesh, lod_meshes);
    run_lod_select(&mut world);
    let level = world.get_component::<LodIndex>(entity).expect("LodIndex is written").0;
    let crossfade = world
        .get_component::<LodCrossfade>(entity)
        .expect("LodCrossfade is written")
        .0;
    (level, crossfade)
}

#[test]
fn lod_select_uses_the_mesh_lod_thresholds() {
    // The import default: two levels whose first boundary sits at 0.4 of the
    // viewport height, 432 px at 1080p, against the geometric 256 px, and
    // whose second sits at 0.15, 162 px, against the geometric 128 px.
    let thresholds = [0.4, 0.15];

    // ~312 px: below the mesh's first band (410.4..453.6 px), above the
    // geometric one (243.2..268.8 px).
    assert_eq!(select_unit_mesh_lod(&thresholds, 2, 6.0), (1, 0.0));
    // ~468 px: above the mesh's band.
    assert_eq!(select_unit_mesh_lod(&thresholds, 2, 4.0), (0, 0.0));
    // ~144 px: below the mesh's second band (153.9..170.1 px), above the
    // geometric one (121.6..134.4 px).
    assert_eq!(select_unit_mesh_lod(&thresholds, 2, 13.0), (2, 0.0));

    // On the boundary itself the entity is halfway through its crossfade.
    let on_boundary = 3f32.sqrt() * 1080.0 / 432.0;
    let (level, crossfade) = select_unit_mesh_lod(&thresholds, 2, on_boundary);
    assert_eq!(level, 0);
    assert!(
        (crossfade - 0.5).abs() < 1e-3,
        "the mesh's boundary sits at the band midpoint, got {crossfade}"
    );
}

#[test]
fn lod_select_switches_skinned_levels_without_a_crossfade() {
    let thresholds = [0.4, 0.15];
    let select = |distance: f32| {
        let mut world = make_lod_world();
        world.register_component::<crate::SkinnedMeshRenderer>("SkinnedMeshRenderer");
        insert_frame_target(&mut world, 1920, 1080);
        spawn_test_camera(&mut world);
        let mesh = make_unit_mesh_handle_with_thresholds(&thresholds);
        let entity = spawn_visible_lod_entity(&mut world, glam::Vec3::new(0.0, 0.0, -distance), mesh, 2);
        world.add_component(entity, crate::SkinnedMeshRenderer::default());
        run_lod_select(&mut world);
        let level = world.get_component::<LodIndex>(entity).expect("LodIndex is written").0;
        let crossfade = world
            .get_component::<LodCrossfade>(entity)
            .expect("LodCrossfade is written")
            .0;
        (level, crossfade)
    };

    // Inside the band a mesh would be halfway through its crossfade.
    assert_eq!(select(3f32.sqrt() * 1080.0 / 432.0), (0, 0.0));
    assert_eq!(select(6.0), (1, 0.0));
}

#[test]
fn lod_select_uses_geometric_thresholds_without_mesh_lod_thresholds() {
    // ~312 px stays above the geometric 256 px band; ~234 px falls below it.
    assert_eq!(select_unit_mesh_lod(&[], 2, 6.0), (0, 0.0));
    assert_eq!(select_unit_mesh_lod(&[], 2, 8.0), (1, 0.0));
}

#[test]
fn lod_select_uses_geometric_thresholds_past_the_mesh_lod_table() {
    // The table covers only the first boundary (432 px); the second falls
    // back to the geometric 128 px (band 121.6..134.4 px).
    let thresholds = [0.4];
    // ~156 px: past the mesh's boundary, above the geometric second one.
    assert_eq!(select_unit_mesh_lod(&thresholds, 3, 12.0), (1, 0.0));
    // ~117 px: below the geometric second boundary.
    assert_eq!(select_unit_mesh_lod(&thresholds, 3, 16.0), (2, 0.0));
}

#[test]
fn lod_select_computes_distance_relative_to_offset_camera() {
    let mut world = make_lod_world();
    insert_frame_target(&mut world, 1920, 1080);
    let cam = spawn_test_camera(&mut world);
    let mut global = world.get_component_mut::<WorldTransform3D>(cam).unwrap();
    *global =
        acacia_ecs::engine::world_transform_3d(
            glam::Vec3::new(0.0, 0.0, 10.0),
            global.rotation().to_glam(),
            global.scale().to_glam(),
        );

    let mesh = make_unit_mesh_handle_with_thresholds(&[]);
    let entity = spawn_visible_lod_entity(&mut world, glam::Vec3::new(0.0, 0.0, 14.0), mesh, 2);
    run_lod_select(&mut world);

    assert_eq!(
        world.get_component::<LodIndex>(entity).expect("LodIndex is written").0,
        0
    );
}

#[test]
fn an_imported_mesh_draws_its_base_up_close_and_each_level_one_boundary_further() {
    use crate::components::MeshFilter;
    use acacia_core::{Aabb3D, AssetId};
    use acacia_ecs::{IntoSystem, System};
    use acacia_loader::Handle;
    use acacia_mesh::Mesh;

    // A base mesh with two imported levels at the import default thresholds:
    // 432 px and 162 px at 1080p.
    let base_id = AssetId::new();
    let base: Handle<Mesh> = Handle::new(base_id);
    acacia_loader::engine::handle_set_loading(&base);
    acacia_loader::engine::handle_set_loaded(
        &base,
        acacia_mesh::engine::mesh_from_data(acacia_mesh::engine::MeshData {
            bounds: Aabb3D::new(glam::Vec3::NEG_ONE.to_script(), Vector3::ONE),
            lods: vec![reference_level(0.4), reference_level(0.15)],
            ..Default::default()
        }),
    );
    let lod = |index: usize| AssetId::subasset(base_id, &format!("lod/{index}"));

    // The drawn mesh and the mesh it fades toward, at `distance`.
    let drawn = |distance: f32| {
        let mut world = make_lod_world();
        insert_frame_target(&mut world, 1920, 1080);
        spawn_test_camera(&mut world);
        let entity = spawn_visible_lod_entity(&mut world, glam::Vec3::new(0.0, 0.0, -distance), base.clone(), 0);
        let mut bridge = lod_bridge_system.into_system();
        bridge.initialize(&mut world);
        bridge.run(&mut world);
        run_lod_select(&mut world);
        let level = world.get_component::<LodIndex>(entity).expect("LodIndex is written").0;
        let crossfade = world
            .get_component::<LodCrossfade>(entity)
            .expect("LodCrossfade is written")
            .0;
        let filter = world.get_component::<MeshFilter>(entity).expect("MeshFilter present");
        (
            filter.lod_mesh_handle(level).id(),
            filter.lod_meshes.get(usize::from(level)).map(Handle::id),
            crossfade,
        )
    };

    assert_eq!(drawn(4.0), (base_id, Some(lod(0)), 0.0), "~468 px: the base mesh");
    assert_eq!(drawn(6.0), (lod(0), Some(lod(1)), 0.0), "~312 px: one boundary out");
    assert_eq!(drawn(13.0), (lod(1), None, 0.0), "~144 px: past the second boundary");

    let (mesh, incoming, crossfade) = drawn(3f32.sqrt() * 1080.0 / 162.0);
    assert_eq!((mesh, incoming), (lod(0), Some(lod(1))), "fading from lod/0 toward lod/1");
    assert!(
        (crossfade - 0.5).abs() < 1e-3,
        "the second boundary sits at the band midpoint, got {crossfade}"
    );
}

/// The entities with a `T` added or written since `reader` last looked, in
/// entity order.
#[cfg(test)]
fn lod_writes<T: acacia_ecs::Component>(
    world: &acacia_ecs::World,
    reader: &mut acacia_ecs::ChangeReader,
) -> Vec<acacia_core::Entity> {
    let read = world.change_read(reader);
    let mut entities: Vec<_> = world
        .iter_component_changes_by_id(acacia_ecs::ComponentTypeId::of::<T>(), read)
        .map(|change| change.entity)
        .collect();
    entities.sort_unstable_by_key(|entity| entity.index());
    reader.advance_to(read.through());
    entities
}

#[test]
fn lod_select_writes_a_level_and_a_fade_only_when_they_differ() {
    use glam::{Quat, Vec3};

    // Boundaries at 432 px and 162 px of a 1080 px viewport; a unit mesh at
    // `distance` covers `sqrt(3) * 1080 / distance` pixels.
    let mesh = make_unit_mesh_handle_with_thresholds(&[0.4, 0.15]);
    let mut world = make_lod_world();
    insert_frame_target(&mut world, 1920, 1080);
    let camera = spawn_test_camera(&mut world);
    // On the first boundary: level 0, halfway through its crossfade.
    let on_boundary = 3f32.sqrt() * 1080.0 / 432.0;
    let fading = spawn_visible_lod_entity(&mut world, Vec3::new(0.0, 0.0, -on_boundary), mesh.clone(), 2);
    // ~312 px: level 1, outside both bands.
    let steady = spawn_visible_lod_entity(&mut world, Vec3::new(0.0, 0.0, -6.0), mesh, 2);
    let none = Vec::<acacia_core::Entity>::new();
    let mut levels = acacia_ecs::ChangeReader::from_start();
    let mut fades = acacia_ecs::ChangeReader::from_start();
    let level = |world: &acacia_ecs::World, entity| world.get_component::<LodIndex>(entity).unwrap().0;
    let fade = |world: &acacia_ecs::World, entity| world.get_component::<LodCrossfade>(entity).unwrap().0;
    let camera_at = |world: &mut acacia_ecs::World, z: f32| {
        *world.get_component_mut::<WorldTransform3D>(camera).unwrap() =
            acacia_ecs::engine::world_transform_3d(Vec3::new(0.0, 0.0, z), Quat::IDENTITY, Vec3::ONE);
        run_lod_select(world);
    };

    run_lod_select(&mut world);
    assert_eq!(lod_writes::<LodIndex>(&world, &mut levels), [fading, steady]);
    assert_eq!(lod_writes::<LodCrossfade>(&world, &mut fades), [fading, steady]);
    assert_eq!((level(&world, fading), level(&world, steady)), (0, 1));
    let halfway = fade(&world, fading);
    assert!((halfway - 0.5).abs() < 1e-3, "got {halfway}");
    assert_eq!(fade(&world, steady), 0.0);

    // Nothing moved: both hold what they have.
    run_lod_select(&mut world);
    assert_eq!(lod_writes::<LodIndex>(&world, &mut levels), none);
    assert_eq!(lod_writes::<LodCrossfade>(&world, &mut fades), none);

    // A step back inside the band moves one fade and no level.
    camera_at(&mut world, 0.1);
    assert_eq!(lod_writes::<LodIndex>(&world, &mut levels), none);
    assert_eq!(lod_writes::<LodCrossfade>(&world, &mut fades), [fading]);
    assert!(fade(&world, fading) > halfway);
    assert_eq!((level(&world, fading), level(&world, steady)), (0, 1));

    // ~77 px and ~72 px: both reach the last level, which has no fade. The
    // one that was fading drops its fade, the other's zero stays as it is.
    camera_at(&mut world, 20.0);
    assert_eq!(lod_writes::<LodIndex>(&world, &mut levels), [fading, steady]);
    assert_eq!(lod_writes::<LodCrossfade>(&world, &mut fades), [fading]);
    assert_eq!((level(&world, fading), level(&world, steady)), (2, 2));
    assert_eq!((fade(&world, fading), fade(&world, steady)), (0.0, 0.0));
}
