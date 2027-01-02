use acacia_core::engine::ToScript;
use std::cell::RefCell;
use std::time::{Duration, Instant};

use acacia_app::App;
use acacia_core::{Asset, AssetId, ComponentTypeId, Entity, PackCompression, Quaternion, Vector3};
use acacia_ecs::{ChangeReader, Children, Component, FixedTimestep, Parent, Transform3D, World, WorldTransform3D};
use acacia_loader::{AssetServer, Catalog, CatalogEntry, GroupDescriptor, GroupId, Handle, MemoryProvider};
use acacia_mesh::{Mesh, MeshLoader, cube_mesh, encode_mesh};
use acacia_navigation::agent_type::{AgentType, NavAgentTypeId};
use acacia_navigation::area::NavAreaId;
use acacia_navigation::settings::NavigationSettings;
use acacia_navigation3d::{
    NavMeshAgent3D, NavMeshObstacle3D, NavMeshSource3D, NavMeshSurface3D, NavigationPlugin3D, NavigationSettings3D,
    NavigationWorld3D, ObstacleShape3D, SourceSurface3D,
};
use glam::Vec3;

use crate::components::MeshFilter;
use crate::navigation::{mesh_evaluated_entity_count, mesh_extraction_count, mesh_pending_removal_counts};
use crate::plugin::RenderPlugin3D;

const DT: f32 = 1.0 / 60.0;

thread_local! {
    static LOGGED: RefCell<Vec<(tracing::Level, String)>> = const { RefCell::new(Vec::new()) };
}

struct Logged;

impl tracing::Subscriber for Logged {
    fn enabled(&self, _: &tracing::Metadata<'_>) -> bool {
        true
    }

    fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        tracing::span::Id::from_u64(1)
    }

    fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}

    fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}

    fn event(&self, event: &tracing::Event<'_>) {
        struct Message(String);
        impl tracing::field::Visit for Message {
            fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
                if field.name() == "message" {
                    self.0 = format!("{value:?}");
                }
            }
        }
        let mut message = Message(String::new());
        event.record(&mut message);
        LOGGED.with_borrow_mut(|logged| logged.push((*event.metadata().level(), message.0)));
    }

    fn enter(&self, _: &tracing::span::Id) {}

    fn exit(&self, _: &tracing::span::Id) {}
}

fn capture_warnings(run: impl FnOnce()) -> Vec<String> {
    LOGGED.with_borrow_mut(Vec::clear);
    acacia_tracing_test_support::with_subscriber(Logged, run);
    LOGGED
        .with_borrow_mut(std::mem::take)
        .into_iter()
        .filter(|(level, _)| *level == tracing::Level::WARN)
        .map(|(_, message)| message)
        .collect()
}

fn app() -> App {
    let mut app = App::new();
    app.add_resource(acacia_app::engine::TimeState::new().into_time());
    app.add_resource(FixedTimestep {
        max_iterations: 1,
        ..Default::default()
    });
    app.add_resource(AssetServer::new());
    app.add_plugin(RenderPlugin3D);
    app.add_plugin(NavigationPlugin3D);
    app.world.register_component::<Transform3D>("Transform3D");
    app.world.register_component::<WorldTransform3D>("WorldTransform3D");
    app.world.register_component::<Parent>("Parent");
    app.world.register_component::<Children>("Children");
    app.world.resource_mut::<NavigationSettings>().agent_types = vec![AgentType {
        id: NavAgentTypeId::new(0),
        radius: 0.25,
        ..AgentType::default()
    }];
    {
        let mut settings = app.world.resource_mut::<NavigationSettings3D>();
        settings.bake.cell_size = 0.25;
        settings.bake.cell_height = 0.1;
        settings.bake.min_region_area = 2;
        settings.bake.merge_region_area = 4;
    }
    app
}

fn tick_once(app: &mut App) {
    {
        let mut timestep = app.world.resource_mut::<FixedTimestep>();
        timestep.accumulator = DT;
        timestep.delta_secs = DT;
    }
    app.update();
}

fn settle(app: &mut App) {
    tick_once(app);
    tick_once(app);
    let deadline = Instant::now() + Duration::from_secs(5);
    while acacia_navigation3d::engine::auto_bake_is_pending(&app.world) {
        assert!(Instant::now() < deadline, "3D render auto-bake timed out");
        std::thread::sleep(Duration::from_millis(2));
        tick_once(app);
    }
}

fn loaded_mesh_handle(mesh: Mesh) -> Handle<Mesh> {
    let handle = Handle::<Mesh>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, mesh);
    handle
}

fn floor_quad_mesh(width: f32, depth: f32) -> Mesh {
    let hw = width * 0.5;
    let hd = depth * 0.5;
    // CCW when viewed from +Y so normal points +Y.
    acacia_mesh::engine::mesh_from_data(acacia_mesh::engine::MeshData {
        positions: vec![[-hw, 0.0, hd], [hw, 0.0, hd], [hw, 0.0, -hd], [-hw, 0.0, -hd]],
        indices: vec![0, 1, 2, 0, 2, 3],
        ..Default::default()
    })
}

fn non_indexed_floor_mesh_with_degenerate(width: f32, depth: f32) -> Mesh {
    let hw = width * 0.5;
    let hd = depth * 0.5;
    acacia_mesh::engine::mesh_from_data(acacia_mesh::engine::MeshData {
        positions: vec![
            // Valid triangle 1
            [-hw, 0.0, hd],
            [hw, 0.0, hd],
            [hw, 0.0, -hd],
            // Degenerate zero-area triangle (collinear)
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [2.0, 0.0, 0.0],
            // Valid triangle 2
            [-hw, 0.0, hd],
            [hw, 0.0, -hd],
            [-hw, 0.0, -hd],
        ],
        ..Default::default()
    })
}

fn ground(app: &App, agent: NavAgentTypeId, point: Vec3) -> Option<(u8, Vec3)> {
    let nav = app.world.resource::<NavigationWorld3D>();
    let query = acacia_navigation3d::engine::query(&nav, agent)?;
    let (poly, at) = query.find_nearest_poly(point, Vec3::new(0.25, 0.75, 0.25))?;
    let area = query.nav_mesh().polygons()[poly as usize].area;
    Some((area, at))
}

fn world_transform(position: Vec3, scale: Vec3) -> WorldTransform3D {
    Transform3D::identity()
        .with_local_position(position.to_script())
        .with_local_rotation(Quaternion::IDENTITY)
        .with_local_scale(scale.to_script())
        .to_world()
}

fn source_written(world: &World, entity: Entity, reader: &mut ChangeReader) -> bool {
    let read = world.change_read(reader);
    reader.advance_to(read.through());
    world
        .component_change_by_id(entity, ComponentTypeId::of::<NavMeshSource3D>(), read)
        .is_some_and(|change| change.added || change.changed)
}

#[test]
fn active_surface_mesh_filter_on_self_and_children_auto_bakes_with_overrides_and_runtime_edits() {
    let mut app = app();
    app.world.resource_mut::<NavigationSettings>().agent_types = vec![
        AgentType {
            id: NavAgentTypeId::new(0),
            radius: 0.25,
            ..AgentType::default()
        },
        AgentType {
            id: NavAgentTypeId::new(1),
            radius: 0.25,
            ..AgentType::default()
        },
    ];

    // Surface with MeshFilter on itself, agent filter [0], area_override 5.
    let self_surface = app.world.spawn();
    app.world.add_component(
        self_surface,
        NavMeshSurface3D::default()
            .with_area_override(Some(NavAreaId::new(5).unwrap()))
            .with_agent_type_ids(vec![NavAgentTypeId::new(0)])
            .with_collect_children(true),
    );
    app.world.add_component(
        self_surface,
        MeshFilter::from_asset_handle(loaded_mesh_handle(floor_quad_mesh(8.0, 8.0))),
    );
    app.world
        .add_component(self_surface, world_transform(Vec3::new(0.0, 0.0, 0.0), Vec3::ONE));

    // Child MeshFilter with non-indexed mesh, degenerate triangle, and mirrored scale.
    let child_floor = app.world.spawn();
    app.world.add_component(
        child_floor,
        MeshFilter::from_asset_handle(loaded_mesh_handle(non_indexed_floor_mesh_with_degenerate(8.0, 8.0))),
    );
    app.world.add_component(
        child_floor,
        world_transform(Vec3::new(20.0, 0.0, 0.0), Vec3::new(-1.0, 1.0, 1.0)),
    );
    app.world.set_parent(child_floor, self_surface);

    // Unowned MeshFilter outside any NavMeshSurface3D must never get a NavMeshSource3D.
    let orphan = app.world.spawn();
    app.world.add_component(
        orphan,
        MeshFilter::from_asset_handle(loaded_mesh_handle(floor_quad_mesh(8.0, 8.0))),
    );
    app.world
        .add_component(orphan, world_transform(Vec3::new(40.0, 0.0, 0.0), Vec3::ONE));

    settle(&mut app);
    assert!(app.world.get_component::<NavMeshSource3D>(orphan).is_none());
    let child_source = app
        .world
        .get_component::<NavMeshSource3D>(child_floor)
        .expect("child MeshFilter under collect_children=true should produce NavMeshSource3D");
    assert_eq!(child_source.surfaces.len(), 1);
    assert_eq!(child_source.surfaces[0].indices.len(), 6, "degenerate triangle skipped");
    assert_eq!(child_source.surfaces[0].area, None);
    drop(child_source);

    let (area_self, _) = ground(&app, NavAgentTypeId::new(0), Vec3::new(0.0, 0.0, 0.0))
        .expect("self MeshFilter should auto-bake for agent 0");
    assert_eq!(area_self, 5);
    let (area_child, _) = ground(&app, NavAgentTypeId::new(0), Vec3::new(20.0, 0.0, 0.0))
        .expect("mirrored non-indexed child MeshFilter should auto-bake for agent 0");
    assert_eq!(area_child, 5);
    assert!(
        ground(&app, NavAgentTypeId::new(1), Vec3::new(0.0, 0.0, 0.0)).is_none(),
        "agent_type_ids=[0] must exclude agent 1"
    );
    assert!(
        ground(&app, NavAgentTypeId::new(0), Vec3::new(40.0, 0.0, 0.0)).is_none(),
        "orphan MeshFilter outside any NavMeshSurface3D must not bake"
    );

    // Turning collect_children off removes the child's source and navmesh coverage.
    app.world
        .get_component_mut::<NavMeshSurface3D>(self_surface)
        .unwrap()
        .set_collect_children(false);
    settle(&mut app);
    assert!(app.world.get_component::<NavMeshSource3D>(child_floor).is_none());
    assert!(ground(&app, NavAgentTypeId::new(0), Vec3::new(0.0, 0.0, 0.0)).is_some());
    assert!(ground(&app, NavAgentTypeId::new(0), Vec3::new(20.0, 0.0, 0.0)).is_none());

    // Runtime transform move & mesh replacement auto-bake without a script call.
    app.world
        .get_component_mut::<MeshFilter>(self_surface)
        .unwrap()
        .set_asset_handle(loaded_mesh_handle(floor_quad_mesh(6.0, 6.0)));
    *app.world.get_component_mut::<WorldTransform3D>(self_surface).unwrap() =
        world_transform(Vec3::new(0.0, 0.0, 30.0), Vec3::ONE);
    settle(&mut app);
    assert!(ground(&app, NavAgentTypeId::new(0), Vec3::new(0.0, 0.0, 0.0)).is_none());
    assert!(ground(&app, NavAgentTypeId::new(0), Vec3::new(0.0, 0.0, 30.0)).is_some());
}

#[test]
fn agents_obstacles_and_their_descendants_are_excluded_from_mesh_nav_sources() {
    let mut app = app();
    let root = app.world.spawn();
    app.world
        .add_component(root, NavMeshSurface3D::default().with_collect_children(true));

    // Walkable floor child.
    let floor = app.world.spawn();
    app.world.add_component(
        floor,
        MeshFilter::from_asset_handle(loaded_mesh_handle(floor_quad_mesh(10.0, 10.0))),
    );
    app.world.add_component(floor, world_transform(Vec3::ZERO, Vec3::ONE));
    app.world.set_parent(floor, root);

    // Character with NavMeshAgent3D on itself + child visual MeshFilter at X=30.
    let agent = app.world.spawn();
    app.world.add_component(agent, NavMeshAgent3D::default());
    app.world.add_component(
        agent,
        MeshFilter::from_asset_handle(loaded_mesh_handle(floor_quad_mesh(8.0, 8.0))),
    );
    app.world
        .add_component(agent, world_transform(Vec3::new(30.0, 0.0, 0.0), Vec3::ONE));
    app.world.set_parent(agent, root);

    let agent_mesh_child = app.world.spawn();
    app.world.add_component(
        agent_mesh_child,
        MeshFilter::from_asset_handle(loaded_mesh_handle(floor_quad_mesh(8.0, 8.0))),
    );
    app.world
        .add_component(agent_mesh_child, world_transform(Vec3::new(50.0, 0.0, 0.0), Vec3::ONE));
    app.world.set_parent(agent_mesh_child, agent);

    // Obstacle with NavMeshObstacle3D on itself + child visual MeshFilter at X=70 / X=90.
    let obstacle = app.world.spawn();
    app.world.add_component(
        obstacle,
        NavMeshObstacle3D::default()
            .with_shape(ObstacleShape3D::box_shape(Vector3::splat(0.5)))
            .unwrap()
            .with_carve(false),
    );
    app.world.add_component(
        obstacle,
        MeshFilter::from_asset_handle(loaded_mesh_handle(floor_quad_mesh(8.0, 8.0))),
    );
    app.world
        .add_component(obstacle, world_transform(Vec3::new(70.0, 0.0, 0.0), Vec3::ONE));
    app.world.set_parent(obstacle, root);

    let obstacle_mesh_child = app.world.spawn();
    app.world.add_component(
        obstacle_mesh_child,
        MeshFilter::from_asset_handle(loaded_mesh_handle(floor_quad_mesh(8.0, 8.0))),
    );
    app.world.add_component(
        obstacle_mesh_child,
        world_transform(Vec3::new(90.0, 0.0, 0.0), Vec3::ONE),
    );
    app.world.set_parent(obstacle_mesh_child, obstacle);

    settle(&mut app);
    assert!(app.world.get_component::<NavMeshSource3D>(floor).is_some());
    assert!(app.world.get_component::<NavMeshSource3D>(agent).is_none());
    assert!(app.world.get_component::<NavMeshSource3D>(agent_mesh_child).is_none());
    assert!(app.world.get_component::<NavMeshSource3D>(obstacle).is_none());
    assert!(
        app.world
            .get_component::<NavMeshSource3D>(obstacle_mesh_child)
            .is_none()
    );
    assert!(ground(&app, NavAgentTypeId::new(0), Vec3::ZERO).is_some());
    assert!(ground(&app, NavAgentTypeId::new(0), Vec3::new(30.0, 0.0, 0.0)).is_none());
    assert!(ground(&app, NavAgentTypeId::new(0), Vec3::new(50.0, 0.0, 0.0)).is_none());
    assert!(ground(&app, NavAgentTypeId::new(0), Vec3::new(70.0, 0.0, 0.0)).is_none());
    assert!(ground(&app, NavAgentTypeId::new(0), Vec3::new(90.0, 0.0, 0.0)).is_none());

    // Adding NavMeshObstacle3D to an existing floor node later clears its render3d NavMeshSource3D.
    app.world.add_component(floor, NavMeshObstacle3D::default());
    tick_once(&mut app);
    assert!(app.world.get_component::<NavMeshSource3D>(floor).is_none());
}

#[derive(Clone, Debug, Default, Component)]
struct FakeTilemap3D;

#[derive(Clone, Debug, Default, Component)]
struct FakeTilemap3DNavState;

#[test]
fn tilemap_and_preexisting_nav_sources_prevent_dual_writers() {
    let mut app = app();
    app.world.register_component::<FakeTilemap3D>("Tilemap3D");
    app.world
        .register_component::<FakeTilemap3DNavState>("Tilemap3DNavigationSourceState");

    let surface = app.world.spawn();
    app.world
        .add_component(surface, NavMeshSurface3D::default().with_collect_children(true));

    // 1. Entity with Tilemap3D + MeshFilter: render3d must not write NavMeshSource3D.
    let tilemap_entity = app.world.spawn();
    let tilemap_marker_source = NavMeshSource3D {
        surfaces: vec![SourceSurface3D {
            vertices: vec![
                Vec3::new(1.0, 2.0, 3.0),
                Vec3::new(4.0, 2.0, 3.0),
                Vec3::new(1.0, 2.0, 6.0),
            ],
            indices: vec![0, 1, 2],
            area: Some(7),
        }],
    };
    app.world.add_component(tilemap_entity, FakeTilemap3D);
    app.world.add_component(tilemap_entity, FakeTilemap3DNavState);
    app.world.add_component(tilemap_entity, tilemap_marker_source.clone());
    app.world.add_component(
        tilemap_entity,
        MeshFilter::from_asset_handle(loaded_mesh_handle(floor_quad_mesh(8.0, 8.0))),
    );
    app.world.set_parent(tilemap_entity, surface);

    // 2. Entity with pre-existing manual NavMeshSource3D + MeshFilter: never overwritten or removed.
    let manual_entity = app.world.spawn();
    let manual_source = NavMeshSource3D {
        surfaces: vec![SourceSurface3D {
            vertices: vec![
                Vec3::new(9.0, 0.0, 0.0),
                Vec3::new(9.0, 0.0, 5.0),
                Vec3::new(14.0, 0.0, 5.0),
            ],
            indices: vec![0, 1, 2],
            area: Some(9),
        }],
    };
    app.world.add_component(manual_entity, manual_source.clone());
    app.world.add_component(
        manual_entity,
        MeshFilter::from_asset_handle(loaded_mesh_handle(floor_quad_mesh(8.0, 8.0))),
    );
    app.world.set_parent(manual_entity, surface);

    // 3. Entity owned by render3d first, then Tilemap3D added without Tilemap3DNavigationSourceState yet.
    let handoff_entity = app.world.spawn();
    app.world.add_component(
        handoff_entity,
        MeshFilter::from_asset_handle(loaded_mesh_handle(floor_quad_mesh(8.0, 8.0))),
    );
    app.world.set_parent(handoff_entity, surface);

    let mut tilemap_reader = ChangeReader::from_cursor(app.world.change_cursor());
    let mut manual_reader = ChangeReader::from_cursor(app.world.change_cursor());

    for _ in 0..5 {
        tick_once(&mut app);
        assert!(!source_written(&app.world, tilemap_entity, &mut tilemap_reader));
        assert!(!source_written(&app.world, manual_entity, &mut manual_reader));
    }
    assert_eq!(
        app.world.get_component::<NavMeshSource3D>(tilemap_entity).as_deref(),
        Some(&tilemap_marker_source)
    );
    assert_eq!(
        app.world.get_component::<NavMeshSource3D>(manual_entity).as_deref(),
        Some(&manual_source)
    );
    assert!(app.world.get_component::<NavMeshSource3D>(handoff_entity).is_some());

    // Removing MeshFilter from manual_entity must NOT remove the manual NavMeshSource3D.
    app.world.remove_component::<MeshFilter>(manual_entity);
    tick_once(&mut app);
    assert_eq!(
        app.world.get_component::<NavMeshSource3D>(manual_entity).as_deref(),
        Some(&manual_source)
    );

    // Adding Tilemap3D to handoff_entity yields ownership cleanly.
    app.world.add_component(handoff_entity, FakeTilemap3D);
    tick_once(&mut app);
    assert!(app.world.get_component::<NavMeshSource3D>(handoff_entity).is_none());
}

#[test]
fn still_scene_does_zero_rebuilds_and_loading_mesh_writes_nothing_until_loaded() {
    let mut app = app();
    let mesh_id = AssetId::new();
    let pending_handle = Handle::<Mesh>::new(mesh_id);
    acacia_loader::engine::handle_set_loading(&pending_handle);

    let surface = app.world.spawn();
    app.world.add_component(surface, NavMeshSurface3D::default());
    app.world
        .add_component(surface, MeshFilter::from_asset_handle(pending_handle.clone()));
    app.world
        .add_component(surface, world_transform(Vec3::ZERO, Vec3::new(6.0, 1.0, 6.0)));

    let mut reader = ChangeReader::from_cursor(app.world.change_cursor());
    let mut writes_while_loading = 0usize;
    let warnings_while_loading = capture_warnings(|| {
        for _ in 0..10 {
            tick_once(&mut app);
            if source_written(&app.world, surface, &mut reader) {
                writes_while_loading += 1;
            }
        }
    });
    assert_eq!(writes_while_loading, 0, "must write nothing while mesh loads");
    assert_eq!(mesh_extraction_count(&app.world), 0);
    assert!(app.world.get_component::<NavMeshSource3D>(surface).is_none());
    assert!(
        warnings_while_loading.is_empty(),
        "must not warn about empty surface while MeshFilter is loading: {warnings_while_loading:?}"
    );

    // Finish loading the mesh: writes NavMeshSource3D exactly once.
    acacia_loader::engine::handle_set_loaded(&pending_handle, cube_mesh());
    tick_once(&mut app);
    assert!(
        source_written(&app.world, surface, &mut reader),
        "must write NavMeshSource3D once on load"
    );
    assert_eq!(mesh_extraction_count(&app.world), 1);

    // 20 still ticks: zero extractions and zero NavMeshSource3D writes.
    let mut still_writes = 0usize;
    let still_warnings = capture_warnings(|| {
        for _ in 0..20 {
            tick_once(&mut app);
            if source_written(&app.world, surface, &mut reader) {
                still_writes += 1;
            }
        }
    });
    assert_eq!(still_writes, 0, "still scene must do zero NavMeshSource3D writes");
    assert_eq!(
        mesh_extraction_count(&app.world),
        1,
        "still scene must do zero triangle extractions"
    );
    assert!(
        still_warnings.is_empty(),
        "covered surface must not warn: {still_warnings:?}"
    );

    // Swapping to another loading handle keeps the existing NavMeshSource3D untouched.
    let next_loading = Handle::<Mesh>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&next_loading);
    app.world
        .get_component_mut::<MeshFilter>(surface)
        .unwrap()
        .set_asset_handle(next_loading.clone());
    for _ in 0..5 {
        tick_once(&mut app);
        assert!(
            !source_written(&app.world, surface, &mut reader),
            "swapping to a loading mesh must not overwrite or remove existing NavMeshSource3D"
        );
    }
    assert!(app.world.get_component::<NavMeshSource3D>(surface).is_some());
    assert_eq!(mesh_extraction_count(&app.world), 1);

    // Failing the handle clears our NavMeshSource3D and warns once on the now-empty surface.
    acacia_loader::engine::handle_set_failed(
        &next_loading,
        acacia_loader::AssetError::NotFound("missing mesh".into()).into(),
    );
    let empty_warnings = capture_warnings(|| {
        for _ in 0..5 {
            tick_once(&mut app);
        }
    });
    assert!(app.world.get_component::<NavMeshSource3D>(surface).is_none());
    assert_eq!(
        empty_warnings.len(),
        1,
        "empty surface after failed MeshFilter should warn once: {empty_warnings:?}"
    );
}

#[test]
fn lifecycle_deactivation_reparenting_server_sync_and_invalid_triangles_work_cleanly() {
    let mut app = app();
    let surface = app.world.spawn();
    app.world
        .add_component(surface, NavMeshSurface3D::default().with_collect_children(true));

    // Mesh with non-finite vertices, out-of-bounds indices, and one valid triangle.
    let mixed_mesh = acacia_mesh::engine::mesh_from_data(acacia_mesh::engine::MeshData {
        positions: vec![
            [0.0, 0.0, 4.0],
            [4.0, 0.0, 4.0],
            [4.0, 0.0, 0.0],
            [f32::NAN, 0.0, 0.0],
            [f32::INFINITY, 0.0, 0.0],
        ],
        indices: vec![0, 1, 2, 0, 3, 2, 0, 4, 2, 0, 1, 99],
        ..Default::default()
    });
    struct SingleCatalog {
        group: GroupDescriptor,
        entry: CatalogEntry,
    }
    impl Catalog for SingleCatalog {
        fn resolve_id(&self, id: AssetId) -> Option<&CatalogEntry> {
            (self.entry.asset_id == id).then_some(&self.entry)
        }
        fn resolve_key(&self, key: &str) -> Option<&CatalogEntry> {
            self.entry.keys.iter().any(|k| k == key).then_some(&self.entry)
        }
        fn resolve_label(&self, _: &str) -> Vec<&CatalogEntry> {
            Vec::new()
        }
        fn group_descriptor(&self, id: GroupId) -> Option<&GroupDescriptor> {
            (self.group.id == id).then_some(&self.group)
        }
        fn all_entries(&self) -> &[CatalogEntry] {
            std::slice::from_ref(&self.entry)
        }
    }

    let mesh_id = AssetId::new();
    let bytes = encode_mesh(&mixed_mesh).unwrap();
    {
        let mut provider = MemoryProvider::new();
        provider.insert(mesh_id, bytes.clone());
        let mut server = app.world.resource_mut::<AssetServer>();
        server.register_loader(MeshLoader);
        server.add_catalog(SingleCatalog {
            group: GroupDescriptor {
                id: GroupId(1),
                file: "meshes.pack".to_owned(),
                compression: PackCompression::None,
                always_loaded: false,
            },
            entry: CatalogEntry {
                asset_id: mesh_id,
                type_name: Mesh::TYPE_NAME.to_owned(),
                content_group: GroupId(1),
                offset: 0,
                compressed_size: bytes.len() as u32,
                uncompressed_size: bytes.len() as u32,
                dependencies: Vec::new(),
                keys: vec!["meshes/mixed.mesh".to_owned()],
                labels: Vec::new(),
            },
        });
        server.add_provider(provider);
    }

    // Start with an unloaded handle referencing mesh_id so SyncMeshAssets
    // loads and resolves it before GenerateRender3DNavigation.
    let child = app.world.spawn();
    app.world
        .add_component(child, MeshFilter::from_asset_handle(Handle::new(mesh_id)));
    app.world.add_component(child, world_transform(Vec3::ZERO, Vec3::ONE));
    app.world.set_parent(child, surface);

    tick_once(&mut app);
    {
        let source = app
            .world
            .get_component::<NavMeshSource3D>(child)
            .expect("SyncMeshAssets + GenerateRender3DNavigation resolves AssetServer mesh");
        assert_eq!(source.surfaces.len(), 1);
        assert_eq!(source.surfaces[0].vertices.len(), 3, "non-finite vertices omitted");
        assert_eq!(source.surfaces[0].indices.len(), 3, "only the valid triangle remains");
        assert!(source.surfaces[0].vertices.iter().all(|v| v.is_finite()));
    }

    // Deactivating clears our NavMeshSource3D; reactivating restores it.
    app.world.set_active(child, false);
    tick_once(&mut app);
    assert!(app.world.get_component::<NavMeshSource3D>(child).is_none());

    app.world.set_active(child, true);
    tick_once(&mut app);
    assert!(app.world.get_component::<NavMeshSource3D>(child).is_some());

    // Reparenting out of NavMeshSurface3D clears our NavMeshSource3D.
    app.world.remove_parent(child);
    tick_once(&mut app);
    assert!(app.world.get_component::<NavMeshSource3D>(child).is_none());

    // Reparenting back and then handing off to Tilemap3D when Tilemap3DNavigationSourceState is
    // already present keeps Tilemap3D's NavMeshSource3D intact.
    app.world.set_parent(child, surface);
    tick_once(&mut app);
    assert!(app.world.get_component::<NavMeshSource3D>(child).is_some());

    app.world.register_component::<FakeTilemap3D>("Tilemap3D");
    app.world
        .register_component::<FakeTilemap3DNavState>("Tilemap3DNavigationSourceState");
    let tilemap_owned = NavMeshSource3D {
        surfaces: vec![SourceSurface3D {
            vertices: vec![Vec3::ZERO, Vec3::Z, Vec3::X],
            indices: vec![0, 1, 2],
            area: Some(2),
        }],
    };
    app.world.add_component(child, FakeTilemap3D);
    app.world.add_component(child, FakeTilemap3DNavState);
    app.world.add_component(child, tilemap_owned.clone());
    tick_once(&mut app);
    assert_eq!(
        app.world.get_component::<NavMeshSource3D>(child).as_deref(),
        Some(&tilemap_owned),
        "handoff with Tilemap3DNavigationSourceState present must preserve Tilemap3D's NavMeshSource3D"
    );
}

#[test]
fn cloned_mesh_keeps_source_ownership_under_surface_and_clears_outside_every_surface() {
    let mut app = app();
    let surface = app.world.spawn();
    app.world
        .add_component(surface, NavMeshSurface3D::default().with_collect_children(true));

    let original = app.world.spawn();
    app.world.add_component(
        original,
        MeshFilter::from_asset_handle(loaded_mesh_handle(floor_quad_mesh(6.0, 6.0))),
    );
    app.world
        .add_component(original, world_transform(Vec3::ZERO, Vec3::ONE));
    app.world.set_parent(original, surface);
    tick_once(&mut app);
    assert!(app.world.get_component::<NavMeshSource3D>(original).is_some());

    let copy_under = app.world.clone_entity_recursive(original, Some(surface)).unwrap();
    let outside_parent = app.world.spawn();
    let copy_outside_parent = app
        .world
        .clone_entity_recursive(original, Some(outside_parent))
        .unwrap();
    let copy_outside_root = app.world.clone_entity_recursive(original, None).unwrap();
    tick_once(&mut app);

    assert!(
        app.world.get_component::<NavMeshSource3D>(copy_under).is_some(),
        "clone placed under an active surface should retain NavMeshSource3D"
    );
    assert!(
        app.world
            .get_component::<NavMeshSource3D>(copy_outside_parent)
            .is_none(),
        "clone placed under a non-surface parent must clear its copied NavMeshSource3D"
    );
    assert!(
        app.world.get_component::<NavMeshSource3D>(copy_outside_root).is_none(),
        "clone placed at root outside every surface must clear its copied NavMeshSource3D"
    );

    app.world.remove_component::<MeshFilter>(original);
    app.world.remove_component::<MeshFilter>(copy_under);
    tick_once(&mut app);
    assert!(
        app.world.get_component::<NavMeshSource3D>(original).is_none(),
        "original should lose NavMeshSource3D when MeshFilter is removed"
    );
    assert!(
        app.world.get_component::<NavMeshSource3D>(copy_under).is_none(),
        "clone under surface must also lose NavMeshSource3D when MeshFilter is removed"
    );
}

#[test]
fn without_surface_and_on_still_ticks_zero_mesh_entities_are_evaluated() {
    let mut app = app();
    let root = app.world.spawn();
    let mesh = loaded_mesh_handle(floor_quad_mesh(4.0, 4.0));
    let mut children = Vec::new();
    for i in 0..32 {
        let child = app.world.spawn();
        app.world
            .add_component(child, MeshFilter::from_asset_handle(mesh.clone()));
        app.world
            .add_component(child, world_transform(Vec3::new(i as f32 * 5.0, 0.0, 0.0), Vec3::ONE));
        app.world.set_parent(child, root);
        children.push(child);
    }

    for _ in 0..3 {
        tick_once(&mut app);
    }
    assert_eq!(
        mesh_evaluated_entity_count(&app.world),
        0,
        "a scene without any NavMeshSurface3D or render3d source must evaluate 0 entities"
    );

    app.world
        .add_component(root, NavMeshSurface3D::default().with_collect_children(true));
    tick_once(&mut app);
    let after_initial = mesh_evaluated_entity_count(&app.world);
    assert!(after_initial >= 32);

    for _ in 0..5 {
        tick_once(&mut app);
    }
    assert_eq!(
        mesh_evaluated_entity_count(&app.world),
        after_initial,
        "a still scene with an active NavMeshSurface3D must evaluate 0 entities per tick"
    );

    app.world
        .get_component_mut::<MeshFilter>(children[0])
        .unwrap()
        .set_asset_handle(loaded_mesh_handle(floor_quad_mesh(2.0, 2.0)));
    tick_once(&mut app);
    assert_eq!(
        mesh_evaluated_entity_count(&app.world),
        after_initial + 1,
        "mutating one MeshFilter must evaluate only that one entity"
    );

    tick_once(&mut app);
    assert_eq!(
        mesh_evaluated_entity_count(&app.world),
        after_initial + 1,
        "subsequent still tick must evaluate 0 entities"
    );
}

#[test]
fn idle_ticks_after_surface_removal_drain_removal_lists() {
    let mut app = app();
    let surface = app.world.spawn();
    app.world
        .add_component(surface, NavMeshSurface3D::default().with_collect_children(true));
    let floor = app.world.spawn();
    app.world.add_component(
        floor,
        MeshFilter::from_asset_handle(loaded_mesh_handle(floor_quad_mesh(4.0, 4.0))),
    );
    app.world.add_component(floor, world_transform(Vec3::ZERO, Vec3::ONE));
    app.world.set_parent(floor, surface);
    tick_once(&mut app);
    assert!(app.world.get_component::<NavMeshSource3D>(floor).is_some());

    app.world.despawn(floor);
    app.world.despawn(surface);
    tick_once(&mut app);
    tick_once(&mut app);

    let mesh = loaded_mesh_handle(floor_quad_mesh(2.0, 2.0));
    let mut spawned = Vec::new();
    for i in 0..8 {
        let parent = app.world.spawn();
        let child = app.world.spawn();
        app.world
            .add_component(child, MeshFilter::from_asset_handle(mesh.clone()));
        app.world
            .add_component(child, world_transform(Vec3::new(i as f32, 0.0, 0.0), Vec3::ONE));
        app.world.set_parent(child, parent);
        spawned.push((parent, child));
    }
    for (parent, child) in spawned {
        app.world.despawn(child);
        app.world.despawn(parent);
    }

    tick_once(&mut app);
    assert_eq!(
        mesh_pending_removal_counts(&app.world),
        (0, 0),
        "idle ticks after a surface is gone must clear both entity and subtree removal lists"
    );
}
