use std::sync::Arc;
use std::time::{Duration, Instant};

use acacia_core::{Asset, AssetId, Entity, HeightmapFormat, Quaternion, Vector3};
use acacia_ecs::hierarchy::Children;
use acacia_ecs::{Changed, IncludeInactive, IntoSystem, Query, Res, ResMut, Resource, System, Transform3D};
use acacia_editor::viewport::ViewportSurfaceKind;
use acacia_editor_host::viewport_contract::ViewportViewMode;
use acacia_editor_test_support::world_view::{TEST_CAPTURE_TIMEOUT, node_3d, test_world};
use acacia_render::ViewHistoryStore;
use acacia_rendering_editor::viewport::ViewportRenderer;
use acacia_rendering_editor::viewport::test_support::asset_hydration::{configure_import_store, record_import_output};
use acacia_rendering_editor::viewport::test_support::moves::assert_an_edit_draws_as_a_reload;
use acacia_rendering_editor::viewport::test_support::scene_view_picking::spawn_cube_node;
use acacia_terrain::engine::terrain3d::{
    TerrainTileDataFields, new_terrain_tile_data, terrain_gpu_storage_tile_uploaded,
};
use acacia_terrain::tile_loader::derived::rebuild_derived_tile_data;
use acacia_terrain::tile_loader::payload::encode_tile;
use acacia_terrain::{
    HoleMask, StoredPhysicsSection, StoredTerrainData, StoredTerrainHeader, StoredTerrainTile, Terrain3D, TerrainData,
    TerrainGpuReleaseQueue, TerrainGpuStorage, TerrainRenderResources, TerrainStreamingSource, TerrainTile,
    TerrainTileData, TexelRect, TileState, write_heights_region,
};
use glam::{Quat, UVec2, Vec3};
use uuid::Uuid;

const GRID: UVec2 = UVec2::new(2, 2);
const TILE_SIZE: f32 = 64.0;
const RESOLUTION: u32 = 65;
const HEIGHT_RANGE: (f32, f32) = (-50.0, 50.0);

fn build_tile_bytes(coord: UVec2, height: f32, punch_center_hole: bool) -> Vec<u8> {
    let texels = (RESOLUTION as usize) * (RESOLUTION as usize);
    let mut heightmap = vec![0u8; texels * HeightmapFormat::R16Unorm.bytes_per_texel()];
    let heights = vec![height; texels];
    write_heights_region(
        &mut heightmap,
        HeightmapFormat::R16Unorm,
        RESOLUTION,
        HEIGHT_RANGE,
        TexelRect::full(RESOLUTION),
        &heights,
    );
    let mut hole_mask = HoleMask::new(RESOLUTION);
    if punch_center_hole {
        for y in 20..=44 {
            for x in 20..=44 {
                let _ = hole_mask.set_hole(x, y, true);
            }
        }
    }
    let mut tile = new_terrain_tile_data(TerrainTileDataFields {
        coord,
        heightmap,
        heightmap_mips: Vec::new(),
        splatmaps: Vec::new(),
        hole_mask,
        detail_density: vec![0u8; texels],
        normal_map: Vec::new(),
    });
    rebuild_derived_tile_data(&mut tile, HeightmapFormat::R16Unorm, HEIGHT_RANGE, TILE_SIZE)
        .expect("rebuild tile derived data");
    encode_tile(&tile, HeightmapFormat::R16Unorm).expect("encode terrain tile")
}

fn publish_terrain_grid(project_root: &std::path::Path, flat_height: f32) -> (AssetId, [(UVec2, AssetId); 4]) {
    let mut tiles = Vec::with_capacity(4);
    let mut tile_ids = [(UVec2::ZERO, AssetId::NIL); 4];
    let mut idx = 0;
    for ty in 0..GRID.y {
        for tx in 0..GRID.x {
            let coord = UVec2::new(tx, ty);
            let id = AssetId::new();
            let bytes = build_tile_bytes(coord, flat_height, false);
            record_import_output(project_root, id, &bytes, TerrainTileData::TYPE_NAME);
            tiles.push(StoredTerrainTile {
                coord: [tx, ty],
                tile: id,
            });
            tile_ids[idx] = (coord, id);
            idx += 1;
        }
    }
    let terrain_id = AssetId::new();
    let stored = StoredTerrainData {
        type_name: Some(TerrainData::TYPE_NAME.to_owned()),
        terrain: StoredTerrainHeader {
            grid_size: [GRID.x, GRID.y],
            tile_world_size: TILE_SIZE,
            height_range: [HEIGHT_RANGE.0, HEIGHT_RANGE.1],
            heightmap_resolution: RESOLUTION,
            splatmap_resolution: RESOLUTION,
            heightmap_format: HeightmapFormat::R16Unorm,
            collision_resolution: 0,
        },
        physics: StoredPhysicsSection {
            friction: 0.7,
            restitution: 0.0,
            collision_filter: acacia_ecs::CollisionFilter {
                membership: u32::MAX,
                mask: u32::MAX,
            },
        },
        layers: Vec::new(),
        tiles,
    };
    let val = acacia_binary::to_value(&stored).expect("serialize StoredTerrainData");
    let bytes = acacia_binary::binary_value::encode(&val).expect("encode StoredTerrainData");
    record_import_output(project_root, terrain_id, &bytes, TerrainData::TYPE_NAME);
    (terrain_id, tile_ids)
}

fn terrain_world_nodes(terrain_id: AssetId) -> Vec<acacia_node::NodeData> {
    let mut terrain_fields = acacia_binary::Table::new();
    terrain_fields.insert(
        "TerrainData".to_string(),
        acacia_binary::Value::String(terrain_id.to_string()),
    );
    // Center tile (0, 0) around the world origin so the default editor camera
    // at (1, 1, 1) looking at (0, 0, 0) directly views tile (0, 0).
    terrain_fields.insert("WorldOriginX".to_string(), acacia_binary::Value::Float(-32.0));
    terrain_fields.insert("WorldOriginZ".to_string(), acacia_binary::Value::Float(-32.0));
    let mut terrain_node = node_3d(Uuid::new_v4(), [0.0; 3]);
    terrain_node.name = "Terrain".into();
    terrain_node
        .components
        .insert("Terrain3D".to_string(), acacia_binary::Value::Table(terrain_fields));

    let mut light_fields = acacia_binary::Table::new();
    light_fields.insert("Intensity".to_string(), acacia_binary::Value::Float(4.0));
    light_fields.insert(
        "Color".to_string(),
        acacia_binary::Value::Array(vec![
            acacia_binary::Value::Float(1.0),
            acacia_binary::Value::Float(0.95),
            acacia_binary::Value::Float(0.85),
            acacia_binary::Value::Float(1.0),
        ]),
    );
    let mut light_node = node_3d(Uuid::new_v4(), [0.0, 20.0, 0.0]);
    light_node.name = "Sun".into();
    if let Some(transform) = light_node.transform_3d.as_mut() {
        transform.rotation = Quat::from_rotation_x(-1.1).to_array();
    }
    light_node.components.insert(
        "DirectionalLight3D".to_string(),
        acacia_binary::Value::Table(light_fields),
    );

    vec![terrain_node, light_node]
}

fn find_terrain_entity(renderer: &ViewportRenderer) -> Entity {
    let mut found = None;
    renderer
        .app
        .world
        .for_each_instance::<Terrain3D>(acacia_ecs::IncludeInactive, |entity, _| {
            found = Some(entity);
        });
    found.expect("Terrain3D entity in viewport world")
}

fn tile_data_arc(renderer: &ViewportRenderer, terrain: Entity, coord: UVec2) -> Arc<TerrainTileData> {
    let children = renderer
        .app
        .world
        .get_component::<Children>(terrain)
        .expect("terrain tile children");
    for &child in &children.0 {
        if let Some(tile) = renderer.app.world.get_component::<TerrainTile>(child)
            && tile.coord == coord
        {
            return tile
                .tile_data
                .as_ref()
                .and_then(|handle| handle.get())
                .expect("tile data loaded");
        }
    }
    panic!("missing tile at {coord:?}");
}

fn wait_until_terrain_settled(renderer: &mut ViewportRenderer, terrain: Entity, expected_tiles: usize) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        renderer.render();
        let status = renderer.viewport_asset_status();
        let active_count = renderer
            .app
            .world
            .get_component::<Children>(terrain)
            .map(|children| {
                children
                    .0
                    .iter()
                    .filter(|&&child| {
                        renderer
                            .app
                            .world
                            .get_component::<TerrainTile>(child)
                            .is_some_and(|tile| tile.state == TileState::Active)
                    })
                    .count()
            })
            .unwrap_or(0);
        if status.loading == 0 && status.failed == 0 && status.missing == 0 && active_count == expected_tiles {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "terrain never settled: status={status:?} active_count={active_count}"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn viewport_world_draws_terrain3d_and_refreshes_only_changed_tile_live() {
    crate::initialize_editor_registry();
    let dir = tempfile::tempdir().unwrap();
    let (terrain_id, tile_ids) = publish_terrain_grid(dir.path(), 0.0);
    let tile_00_id = tile_ids[0].1;

    let Some(gpu) = acacia_rendering_editor::viewport_world::shared_test_gpu() else {
        return;
    };

    // Capture empty world baseline to know the exact viewport clear pixel color.
    let mut empty_renderer = ViewportRenderer::new_with_gpu(64, 64, gpu.clone());
    empty_renderer.set_view_mode(ViewportViewMode::D3);
    empty_renderer
        .set_world(&test_world(vec![node_3d(Uuid::new_v4(), [0.0; 3])]))
        .unwrap();
    let empty_pixels = empty_renderer
        .capture_frame(ViewportSurfaceKind::EditorWorld, TEST_CAPTURE_TIMEOUT)
        .unwrap();
    let clear_center = empty_pixels.as_chunks::<4>().0[32 * 64 + 32];

    let mut renderer = ViewportRenderer::new_with_gpu(64, 64, gpu);
    renderer.set_view_mode(ViewportViewMode::D3);
    configure_import_store(&mut renderer, dir.path());
    renderer
        .set_world(&test_world(terrain_world_nodes(terrain_id)))
        .unwrap();

    let terrain = find_terrain_entity(&renderer);
    wait_until_terrain_settled(&mut renderer, terrain, 4);

    let before_pixels = renderer
        .capture_frame(ViewportSurfaceKind::EditorWorld, TEST_CAPTURE_TIMEOUT)
        .unwrap();
    let before_center = before_pixels.as_chunks::<4>().0[32 * 64 + 32];
    assert_ne!(
        before_center, clear_center,
        "center pixel must show rendered 3D terrain rather than empty clear color {clear_center:?}"
    );

    let arc_00_before = tile_data_arc(&renderer, terrain, UVec2::new(0, 0));
    let arc_10_before = tile_data_arc(&renderer, terrain, UVec2::new(1, 0));
    {
        let storage = renderer
            .app
            .world
            .get_component::<TerrainGpuStorage>(terrain)
            .expect("TerrainGpuStorage allocated");
        assert!(terrain_gpu_storage_tile_uploaded(
            &storage,
            UVec2::new(0, 0),
            &arc_00_before
        ));
        assert!(terrain_gpu_storage_tile_uploaded(
            &storage,
            UVec2::new(1, 0),
            &arc_10_before
        ));
    }

    // Rewrite ONLY tile (0, 0) with a center hole and refresh only that asset ID.
    let edited_tile_00 = build_tile_bytes(UVec2::new(0, 0), 0.0, true);
    record_import_output(dir.path(), tile_00_id, &edited_tile_00, TerrainTileData::TYPE_NAME);
    renderer.refresh_imported_assets(&[tile_00_id], &[]).unwrap();

    let after_pixels = renderer
        .capture_frame(ViewportSurfaceKind::EditorWorld, TEST_CAPTURE_TIMEOUT)
        .unwrap();
    let after_center = after_pixels.as_chunks::<4>().0[32 * 64 + 32];
    assert_ne!(
        after_center, before_center,
        "center pixel must update live after tile (0, 0) refresh without reloading the world"
    );

    let arc_00_after = tile_data_arc(&renderer, terrain, UVec2::new(0, 0));
    let arc_10_after = tile_data_arc(&renderer, terrain, UVec2::new(1, 0));
    assert!(
        !Arc::ptr_eq(&arc_00_before, &arc_00_after),
        "changed tile (0, 0) must reload to a new Arc<TerrainTileData>"
    );
    assert!(
        Arc::ptr_eq(&arc_10_before, &arc_10_after),
        "untouched tile (1, 0) must keep its exact Arc<TerrainTileData> instance"
    );
}

#[test]
fn idle_frame_uploads_nothing_and_marks_no_terrain_state_changed() {
    #[derive(Default, Debug, PartialEq, Eq)]
    struct TerrainChangeReport {
        release_queue_changed: bool,
        render_resources_changed: bool,
        terrain_changed: usize,
        tiles_changed: usize,
        storage_changed: usize,
        streaming_source_changed: usize,
    }
    impl Resource for TerrainChangeReport {}

    #[allow(clippy::type_complexity)]
    fn observe_changes(
        queue: Res<'_, TerrainGpuReleaseQueue>,
        render_resources: Option<Res<'_, TerrainRenderResources>>,
        terrains: Query<'_, Entity, IncludeInactive, Changed<Terrain3D>>,
        tiles: Query<'_, Entity, IncludeInactive, Changed<TerrainTile>>,
        storages: Query<'_, Entity, IncludeInactive, Changed<TerrainGpuStorage>>,
        sources: Query<'_, Entity, IncludeInactive, Changed<TerrainStreamingSource>>,
        mut report: ResMut<'_, TerrainChangeReport>,
    ) {
        report.release_queue_changed = queue.is_changed();
        report.render_resources_changed = render_resources.is_some_and(|res| res.is_changed());
        report.terrain_changed = terrains.iter().count();
        report.tiles_changed = tiles.iter().count();
        report.storage_changed = storages.iter().count();
        report.streaming_source_changed = sources.iter().count();
    }

    crate::initialize_editor_registry();
    let dir = tempfile::tempdir().unwrap();
    let (terrain_id, _) = publish_terrain_grid(dir.path(), 0.0);

    let Some(gpu) = acacia_rendering_editor::viewport_world::shared_test_gpu() else {
        return;
    };
    let mut renderer = ViewportRenderer::new_with_gpu(64, 64, gpu);
    renderer.set_view_mode(ViewportViewMode::D3);
    configure_import_store(&mut renderer, dir.path());
    renderer
        .set_world(&test_world(terrain_world_nodes(terrain_id)))
        .unwrap();

    let terrain = find_terrain_entity(&renderer);
    wait_until_terrain_settled(&mut renderer, terrain, 4);
    // One extra settled frame ensures view uniform and slot map caches are warm.
    renderer.render();

    renderer.app.world.insert_resource(TerrainChangeReport::default());
    let mut observer = observe_changes.into_system();
    observer.initialize(&mut renderer.app.world);
    // Consume prior change stamps.
    observer.run(&mut renderer.app.world);

    let arc_00_before = tile_data_arc(&renderer, terrain, UVec2::new(0, 0));
    let arc_10_before = tile_data_arc(&renderer, terrain, UVec2::new(1, 0));

    // Run an idle frame on the default (TAA-jittered) World View: terrain
    // components, GPU storage, streaming source, and release queue stay quiet.
    renderer.render();
    observer.run(&mut renderer.app.world);

    let report = renderer.app.world.resource::<TerrainChangeReport>();
    assert!(
        !report.release_queue_changed
            && report.terrain_changed == 0
            && report.tiles_changed == 0
            && report.storage_changed == 0
            && report.streaming_source_changed == 0,
        "an idle frame must not mark terrain components, storage, or release queue changed: {report:?}"
    );
    drop(report);
    assert!(Arc::ptr_eq(
        &arc_00_before,
        &tile_data_arc(&renderer, terrain, UVec2::new(0, 0))
    ));
    assert!(Arc::ptr_eq(
        &arc_10_before,
        &tile_data_arc(&renderer, terrain, UVec2::new(1, 0))
    ));

    // With temporal AA jitter removed, the camera projection is identical across
    // frames so even TerrainRenderResources stays untouched on an idle frame.
    assert!(
        renderer
            .app
            .world
            .resource_mut::<acacia_render::AcaciaRenderer>()
            .remove_feature("acacia::temporal_anti_aliasing")
    );
    renderer.render();
    observer.run(&mut renderer.app.world);

    renderer.render();
    observer.run(&mut renderer.app.world);

    let static_report = renderer.app.world.resource::<TerrainChangeReport>();
    assert_eq!(
        *static_report,
        TerrainChangeReport::default(),
        "an idle unjittered frame must not mark any terrain component or resource changed"
    );
}

#[test]
fn editor_camera_streaming_source_tracks_surface_and_stays_out_of_scene() {
    crate::initialize_editor_registry();
    let dir = tempfile::tempdir().unwrap();
    let (terrain_id, _) = publish_terrain_grid(dir.path(), 0.0);

    let mut renderer = ViewportRenderer::new(64, 64);
    renderer.set_view_mode(ViewportViewMode::D3);
    configure_import_store(&mut renderer, dir.path());
    renderer
        .set_world(&test_world(terrain_world_nodes(terrain_id)))
        .unwrap();

    let terrain = find_terrain_entity(&renderer);
    wait_until_terrain_settled(&mut renderer, terrain, 4);

    assert!(
        renderer
            .app
            .world
            .get_component::<TerrainStreamingSource>(renderer.camera)
            .is_some(),
        "Editor surface must attach TerrainStreamingSource to the editor camera"
    );
    assert!(
        !renderer.entity_to_node.contains_key(&renderer.camera),
        "editor camera must never appear in entity_to_node / authored scene hierarchy"
    );

    // Switching to Runtime surface removes the editor camera's streaming source.
    renderer.render_runtime();
    assert!(
        renderer
            .app
            .world
            .get_component::<TerrainStreamingSource>(renderer.camera)
            .is_none(),
        "Runtime surface must remove TerrainStreamingSource from the editor camera"
    );

    // Returning to Editor surface restores it cleanly.
    renderer.render();
    assert!(
        renderer
            .app
            .world
            .get_component::<TerrainStreamingSource>(renderer.camera)
            .is_some(),
        "Editor surface must re-attach TerrainStreamingSource on return from Runtime"
    );
}

#[test]
fn picking_hits_terrain3d_ignores_holes_and_picks_nearest_with_mesh() {
    crate::initialize_editor_registry();
    let dir = tempfile::tempdir().unwrap();
    let (terrain_id, tile_ids) = publish_terrain_grid(dir.path(), 0.0);
    let tile_00_id = tile_ids[0].1;

    let mut renderer = ViewportRenderer::new(256, 256);
    renderer.set_view_mode(ViewportViewMode::D3);
    configure_import_store(&mut renderer, dir.path());
    let nodes = terrain_world_nodes(terrain_id);
    let terrain_node_id = nodes[0].id.to_string();
    renderer.set_world(&test_world(nodes)).unwrap();

    let terrain = find_terrain_entity(&renderer);
    wait_until_terrain_settled(&mut renderer, terrain, 4);

    assert_eq!(
        renderer.pick_node_at(128.0, 128.0).as_deref(),
        Some(terrain_node_id.as_str())
    );

    // A cube behind the terrain loses to the terrain; a cube in front wins.
    let cube = spawn_cube_node(&mut renderer, "cube", Vec3::splat(-0.5), 0.2);
    assert_eq!(
        renderer.pick_node_at(128.0, 128.0).as_deref(),
        Some(terrain_node_id.as_str()),
        "terrain at origin lies closer to camera (1,1,1) than cube at (-0.5,-0.5,-0.5)"
    );

    let in_front = Transform3D::identity()
        .with_local_position(Vector3::splat(0.4))
        .with_local_rotation(Quaternion::IDENTITY)
        .with_local_scale(Vector3::splat(0.2));
    renderer.app.world.add_component(cube, in_front);
    renderer.app.world.add_component(cube, in_front.to_world());
    assert_eq!(
        renderer.pick_node_at(128.0, 128.0).as_deref(),
        Some("cube"),
        "cube in front of terrain must win nearest-hit picking"
    );

    // Punch a hole at the center and move the cube out of the ray: hole is not a hit.
    let out_of_way = Transform3D::identity()
        .with_local_position(Vector3::new(50.0, 50.0, 50.0))
        .with_local_rotation(Quaternion::IDENTITY)
        .with_local_scale(Vector3::splat(0.2));
    renderer.app.world.add_component(cube, out_of_way);
    renderer.app.world.add_component(cube, out_of_way.to_world());
    let holed_tile = build_tile_bytes(UVec2::new(0, 0), 0.0, true);
    record_import_output(dir.path(), tile_00_id, &holed_tile, TerrainTileData::TYPE_NAME);
    renderer.refresh_imported_assets(&[tile_00_id], &[]).unwrap();
    renderer.render();

    assert_eq!(
        renderer.pick_node_at(128.0, 128.0),
        None,
        "a terrain hole must not be a hit"
    );

    // Move the cube behind the hole: the ray passes through the hole and picks the cube.
    let behind_hole = Transform3D::identity()
        .with_local_position(Vector3::splat(-0.5))
        .with_local_rotation(Quaternion::IDENTITY)
        .with_local_scale(Vector3::splat(0.2));
    renderer.app.world.add_component(cube, behind_hole);
    renderer.app.world.add_component(cube, behind_hole.to_world());
    assert_eq!(
        renderer.pick_node_at(128.0, 128.0).as_deref(),
        Some("cube"),
        "a terrain hole must let the ray pass to the cube behind it"
    );
}

#[test]
fn a_moved_terrain3d_draws_as_a_reload_of_its_world_does() {
    crate::initialize_editor_registry();
    let dir = tempfile::tempdir().unwrap();
    let (terrain_id, _) = publish_terrain_grid(dir.path(), 0.0);
    let mut before = test_world(terrain_world_nodes(terrain_id));
    before.nodes[1].components.insert(
        "DirectionalLight3D".into(),
        toml::from_str("intensity = 100000.0\ncasts_shadows = false").unwrap(),
    );
    let mut moved = before.clone();
    let transform = moved.nodes[0].transform_3d.as_mut().unwrap();
    transform.position = [0.0, 0.2, 0.0];
    transform.rotation = Quat::from_rotation_z(0.3).to_array();
    // A terrain is drawn from its world origin whatever its node's transform,
    // so the sun turns down on it for the picture to show a move.
    moved.nodes[1].transform_3d.as_mut().unwrap().rotation = Quat::from_rotation_x(1.1).to_array();
    let view = || {
        let mut view = ViewportRenderer::new(64, 64);
        view.set_view_mode(ViewportViewMode::D3);
        configure_import_store(&mut view, dir.path());
        view
    };
    assert_an_edit_draws_as_a_reload(view, &before, &moved, ViewportSurfaceKind::EditorWorld, |view| {
        let terrain = find_terrain_entity(view);
        wait_until_terrain_settled(view, terrain, 4);
        // Its tiles arrive after some number of frames, and each frame jitters
        // the editor camera by another step: both pictures start from none.
        let camera = view.camera;
        view.app.world.resource_mut::<ViewHistoryStore>().cut_camera(camera);
    });
}
