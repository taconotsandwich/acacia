use crate::engine::Tilemap3DHandles;
use acacia_core::engine::ToScript;
use std::collections::HashMap;
use std::ops::RangeInclusive;
use std::time::{Duration, Instant};

use acacia_app::App;
use acacia_core::{AssetId, Entity, Quaternion, Vector3, Vector3Int};
use acacia_ecs::FixedTimestep;
use acacia_ecs::transform3d::WorldTransform3D;
use acacia_ecs::world::World;
use acacia_loader::{AssetServer, Handle};
use acacia_mesh::{Mesh, MeshLoader, cube_mesh, encode_mesh};
use acacia_navigation::agent_type::{AgentType, NavAgentTypeId};
use acacia_navigation::settings::NavigationSettings;
use acacia_navigation3d::{NavMeshSource3D, NavigationPlugin3D, NavigationSettings3D, NavigationWorld3D};
use glam::{Affine3A, IVec3, Vec3};

use crate::{
    CellOrientation, TileBox3D, TileCell3D, TileCollision3D, TileDef3D, TileNavigationSource3D, TilePart3D, Tilemap3D,
    TilemapPlugin3D, Tileset3D,
};

const UNIT_BOX: TileCollision3D = TileCollision3D::Box(Some(TileBox3D {
    center: Vec3::ZERO,
    size: Vec3::ONE,
}));

fn app() -> App {
    let mut app = App::new();
    app.add_resource(acacia_app::engine::TimeState::new().into_time());
    app.add_resource(FixedTimestep {
        max_iterations: 1,
        ..Default::default()
    });
    app.add_plugin(TilemapPlugin3D);
    app.add_plugin(NavigationPlugin3D);
    app.world.register_component::<WorldTransform3D>("WorldTransform3D");
    app.world.resource_mut::<NavigationSettings>().agent_types = vec![AgentType {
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
        timestep.accumulator = 1.0 / 60.0;
        timestep.delta_secs = 1.0 / 60.0;
    }
    app.update();
}

/// Run one frame so `PreRender` builds/updates `NavMeshSource3D`, then a second
/// frame to launch the `FixedUpdate` async bake and poll until settled.
fn settle(app: &mut App) {
    tick_once(app);
    tick_once(app);
    let deadline = Instant::now() + Duration::from_secs(5);
    while acacia_navigation3d::engine::auto_bake_is_pending(&app.world) {
        assert!(Instant::now() < deadline, "3D tilemap auto-bake timed out");
        std::thread::sleep(Duration::from_millis(2));
        tick_once(app);
    }
}

fn tile(id: u32, collision: TileCollision3D, navigation: TileNavigationSource3D) -> TileDef3D {
    TileDef3D {
        id,
        name: String::new(),
        preview: AssetId::NIL,
        parts: Vec::new(),
        collision,
        navigation,
        navigation_area: None,
        shadow_casting_mode: acacia_core::ShadowCastingMode::On,
        properties: HashMap::new(),
        auto_tile: None,
        scene: None,
        draw: true,
    }
}

fn spawn_tilemap(world: &mut World, position: Vec3, tiles: Vec<TileDef3D>, cells: &[(IVec3, u32)]) -> Entity {
    let tileset = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&tileset);
    acacia_loader::engine::handle_set_loaded(&tileset, Tileset3D::new(tiles).unwrap());
    let mut tilemap = Tilemap3D::new();
    tilemap.set_tileset_handle(tileset);
    for &(cell, id) in cells {
        tilemap
            .set_tile(cell.to_script(), TileCell3D::new(id, CellOrientation::IDENTITY))
            .unwrap();
    }
    let entity = world.spawn();
    world.add_component(entity, tilemap);
    world.add_component(
        entity,
        acacia_ecs::Transform3D::identity()
            .with_local_position(position.to_script())
            .with_local_rotation(Quaternion::IDENTITY)
            .with_local_scale(Vector3::ONE)
            .to_world(),
    );
    entity
}

fn floor(xs: RangeInclusive<i32>, zs: RangeInclusive<i32>, id: u32) -> Vec<(IVec3, u32)> {
    xs.flat_map(|x| zs.clone().map(move |z| (IVec3::new(x, 0, z), id)))
        .collect()
}

fn ground(app: &App, point: Vec3) -> Option<Vec3> {
    let nav = app.world.resource::<NavigationWorld3D>();
    let query = acacia_navigation3d::engine::query(&nav, NavAgentTypeId::new(0))?;
    query
        .find_nearest_poly(point, Vec3::new(0.1, 0.5, 0.1))
        .map(|(_, at)| at)
}

#[test]
fn painted_floor_auto_bakes_and_tile_edits_update_the_world_mesh() {
    let mut app = app();
    let origin = Vec3::new(10.0, 2.0, -5.0);
    let mut floor_tile = tile(0, UNIT_BOX, TileNavigationSource3D::Collision);
    floor_tile.navigation_area = Some(4);
    let entity = spawn_tilemap(&mut app.world, origin, vec![floor_tile], &floor(-3..=3, -3..=3, 0));

    settle(&mut app);
    assert!(app.world.get_component::<NavMeshSource3D>(entity).is_some());
    let center = origin + Vec3::new(0.5, 1.0, 0.5);
    let walkable = ground(&app, origin + Vec3::new(2.5, 1.0, 2.5)).expect("the floor top is walkable in world space");
    assert!((walkable.y - (origin.y + 1.0)).abs() < 0.25, "{walkable}");
    assert!(ground(&app, center).is_some(), "center cell starts walkable");
    {
        let nav = app.world.resource::<NavigationWorld3D>();
        let query = acacia_navigation3d::engine::query(&nav, NavAgentTypeId::new(0)).unwrap();
        assert!(query.nav_mesh().polygons().iter().all(|poly| poly.area == 4));
    }

    // Erase the center cell at runtime without a script bake call: the hole appears automatically.
    app.world
        .get_component_mut::<Tilemap3D>(entity)
        .unwrap()
        .set_tile(Vector3Int::ZERO, TileCell3D::EMPTY)
        .unwrap();
    settle(&mut app);
    assert!(ground(&app, center).is_none(), "the erased cell becomes a hole");
    assert!(ground(&app, origin + Vec3::new(2.5, 1.0, 2.5)).is_some());

    // Deactivating the tilemap entity clears its source and unloads the auto-baked navmesh.
    app.world.set_active(entity, false);
    settle(&mut app);
    assert!(app.world.get_component::<NavMeshSource3D>(entity).is_none());
    assert!(
        app.world
            .resource::<NavigationWorld3D>()
            .loaded_agent_types()
            .is_empty()
    );
}

#[test]
fn navigation_none_tiles_add_no_surface() {
    let mut alone = app();
    let tiles = vec![tile(0, UNIT_BOX, TileNavigationSource3D::None)];
    let entity = spawn_tilemap(&mut alone.world, Vec3::ZERO, tiles, &floor(0..=2, 0..=2, 0));
    settle(&mut alone);
    assert!(
        alone
            .world
            .get_component::<NavMeshSource3D>(entity)
            .unwrap()
            .surfaces
            .is_empty()
    );
    assert!(
        alone
            .world
            .resource::<NavigationWorld3D>()
            .loaded_agent_types()
            .is_empty()
    );

    let mut app = app();
    let tiles = vec![
        tile(0, UNIT_BOX, TileNavigationSource3D::Collision),
        tile(1, UNIT_BOX, TileNavigationSource3D::None),
    ];
    let mut cells = floor(-4..=-1, -1..=1, 0);
    cells.extend(floor(1..=4, -1..=1, 1));
    spawn_tilemap(&mut app.world, Vec3::ZERO, tiles, &cells);
    settle(&mut app);
    assert!(ground(&app, Vec3::new(-2.0, 1.0, 0.5)).is_some());
    assert!(
        ground(&app, Vec3::new(3.0, 1.0, 0.5)).is_none(),
        "navigation none tiles bake nothing"
    );
}

#[test]
fn mesh_tiles_wait_for_loading_assets_and_bake_into_their_area_once_loaded() {
    use std::sync::{Arc, Condvar, Mutex};

    use acacia_core::{Asset, PackCompression};
    use acacia_loader::{AssetError, AssetProvider, Catalog, CatalogEntry, GroupDescriptor, GroupId};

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

    struct GatedProvider {
        id: AssetId,
        bytes: Vec<u8>,
        gate: Arc<(Mutex<bool>, Condvar)>,
    }
    impl AssetProvider for GatedProvider {
        fn can_serve(&self, _: &GroupDescriptor, entry: &CatalogEntry) -> bool {
            entry.asset_id == self.id
        }
        fn fetch(&self, _: &GroupDescriptor, _: &CatalogEntry) -> Result<Vec<u8>, AssetError> {
            let (lock, cvar) = &*self.gate;
            let mut open = lock.lock().unwrap();
            while !*open {
                open = cvar.wait(open).unwrap();
            }
            Ok(self.bytes.clone())
        }
    }

    let mut app = app();
    let cube = AssetId::new();
    let bytes = encode_mesh(&cube_mesh()).unwrap();
    let gate = Arc::new((Mutex::new(false), Condvar::new()));
    struct ReleaseGateOnDrop(Arc<(Mutex<bool>, Condvar)>);
    impl Drop for ReleaseGateOnDrop {
        fn drop(&mut self) {
            let (lock, cvar) = &*self.0;
            if let Ok(mut open) = lock.lock() {
                *open = true;
                cvar.notify_all();
            }
        }
    }
    let _release_gate = ReleaseGateOnDrop(Arc::clone(&gate));
    let pending_mesh = {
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
                asset_id: cube,
                type_name: Mesh::TYPE_NAME.to_owned(),
                content_group: GroupId(1),
                offset: 0,
                compressed_size: bytes.len() as u32,
                uncompressed_size: bytes.len() as u32,
                dependencies: Vec::new(),
                keys: vec!["meshes/cube.mesh".to_owned()],
                labels: Vec::new(),
            },
        });
        server.add_provider(GatedProvider {
            id: cube,
            bytes,
            gate: Arc::clone(&gate),
        });
        server.load::<Mesh>(cube)
    };

    let mut floor_tile = tile(0, TileCollision3D::None, TileNavigationSource3D::Mesh);
    floor_tile.parts.push(TilePart3D {
        mesh: cube,
        material: AssetId::NIL,
        transform: Affine3A::IDENTITY,
    });
    floor_tile.navigation_area = Some(3);

    // Start with the tileset itself still loading.
    let tileset_handle = Handle::<Tileset3D>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&tileset_handle);
    let mut tilemap = Tilemap3D::new();
    tilemap.set_tileset_handle(tileset_handle.clone());
    for (cell, id) in floor(-2..=2, -2..=2, 0) {
        tilemap
            .set_tile(cell.to_script(), TileCell3D::new(id, CellOrientation::IDENTITY))
            .unwrap();
    }
    let entity = app.world.spawn();
    app.world.add_component(entity, tilemap);
    app.world.add_component(entity, WorldTransform3D::default());

    for _ in 0..3 {
        tick_once(&mut app);
        assert!(app.world.get_component::<NavMeshSource3D>(entity).is_none());
    }

    // Finish loading the tileset while the tile mesh is still loading.
    acacia_loader::engine::handle_set_loaded(&tileset_handle, Tileset3D::new(vec![floor_tile]).unwrap());
    for _ in 0..3 {
        tick_once(&mut app);
        assert!(app.world.get_component::<NavMeshSource3D>(entity).is_none());
    }

    // Release the pending mesh fetch and wait for the async loader to finish.
    {
        let (lock, cvar) = &*gate;
        *lock.lock().unwrap() = true;
        cvar.notify_all();
    }
    let load_deadline = Instant::now() + Duration::from_secs(5);
    while pending_mesh.get().is_none() {
        assert!(Instant::now() < load_deadline, "gated mesh load timed out");
        std::thread::sleep(Duration::from_millis(2));
        tick_once(&mut app);
    }
    settle(&mut app);

    let walkable = ground(&app, Vec3::new(0.5, 1.0, 0.5)).expect("the cube tops are walkable");
    assert!((walkable.y - 1.0).abs() < 0.25, "{walkable}");
    let nav = app.world.resource::<NavigationWorld3D>();
    let polygons = acacia_navigation3d::engine::query(&nav, NavAgentTypeId::new(0))
        .unwrap()
        .nav_mesh()
        .polygons();
    assert!(!polygons.is_empty());
    assert!(polygons.iter().all(|polygon| polygon.area == 3));
}

#[test]
fn partial_loading_mesh_across_chunks_writes_nothing_until_loaded_then_writes_once() {
    use std::sync::{Arc, Condvar, Mutex};

    use acacia_core::{Asset, ComponentTypeId, PackCompression};
    use acacia_ecs::ChangeReader;
    use acacia_loader::{AssetError, AssetProvider, Catalog, CatalogEntry, GroupDescriptor, GroupId};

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

    struct GatedProvider {
        id: AssetId,
        bytes: Vec<u8>,
        gate: Arc<(Mutex<bool>, Condvar)>,
    }
    impl AssetProvider for GatedProvider {
        fn can_serve(&self, _: &GroupDescriptor, entry: &CatalogEntry) -> bool {
            entry.asset_id == self.id
        }
        fn fetch(&self, _: &GroupDescriptor, _: &CatalogEntry) -> Result<Vec<u8>, AssetError> {
            let (lock, cvar) = &*self.gate;
            let mut open = lock.lock().unwrap();
            while !*open {
                open = cvar.wait(open).unwrap();
            }
            Ok(self.bytes.clone())
        }
    }

    fn source_written(world: &World, entity: Entity, reader: &mut ChangeReader) -> bool {
        let read = world.change_read(reader);
        reader.advance_to(read.through());
        world
            .component_change_by_id(entity, ComponentTypeId::of::<NavMeshSource3D>(), read)
            .is_some_and(|change| change.added || change.changed)
    }

    let mut app = app();
    let cube = AssetId::new();
    let bytes = encode_mesh(&cube_mesh()).unwrap();
    let gate = Arc::new((Mutex::new(false), Condvar::new()));
    struct ReleaseGateOnDrop(Arc<(Mutex<bool>, Condvar)>);
    impl Drop for ReleaseGateOnDrop {
        fn drop(&mut self) {
            let (lock, cvar) = &*self.0;
            if let Ok(mut open) = lock.lock() {
                *open = true;
                cvar.notify_all();
            }
        }
    }
    let _release_gate = ReleaseGateOnDrop(Arc::clone(&gate));
    let pending_mesh = {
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
                asset_id: cube,
                type_name: Mesh::TYPE_NAME.to_owned(),
                content_group: GroupId(1),
                offset: 0,
                compressed_size: bytes.len() as u32,
                uncompressed_size: bytes.len() as u32,
                dependencies: Vec::new(),
                keys: vec!["meshes/cube.mesh".to_owned()],
                labels: Vec::new(),
            },
        });
        server.add_provider(GatedProvider {
            id: cube,
            bytes,
            gate: Arc::clone(&gate),
        });
        server.load::<Mesh>(cube)
    };

    let box_tile = tile(0, UNIT_BOX, TileNavigationSource3D::Collision);
    let mut mesh_tile = tile(1, TileCollision3D::None, TileNavigationSource3D::Mesh);
    mesh_tile.parts.push(TilePart3D {
        mesh: cube,
        material: AssetId::NIL,
        transform: Affine3A::IDENTITY,
    });
    let mut cells = floor(0..=2, 0..=2, 0);
    for x in 32..=34 {
        for z in 0..=2 {
            cells.push((IVec3::new(x, 0, z), 1));
        }
    }
    let entity = spawn_tilemap(&mut app.world, Vec3::ZERO, vec![box_tile, mesh_tile], &cells);
    let mut reader = ChangeReader::from_cursor(app.world.change_cursor());

    let mut writes_while_loading = 0usize;
    for _ in 0..10 {
        tick_once(&mut app);
        if source_written(&app.world, entity, &mut reader) {
            writes_while_loading += 1;
        }
    }
    assert_eq!(
        writes_while_loading, 0,
        "NavMeshSource3D must not be written while rebuild_all waits on a loading part mesh"
    );
    assert!(app.world.get_component::<NavMeshSource3D>(entity).is_none());

    {
        let (lock, cvar) = &*gate;
        *lock.lock().unwrap() = true;
        cvar.notify_all();
    }
    let mut writes_after_load = 0usize;
    let load_deadline = Instant::now() + Duration::from_secs(5);
    while pending_mesh.get().is_none() {
        assert!(Instant::now() < load_deadline, "gated mesh load timed out");
        std::thread::sleep(Duration::from_millis(2));
        tick_once(&mut app);
        if source_written(&app.world, entity, &mut reader) {
            writes_after_load += 1;
        }
    }
    for _ in 0..5 {
        tick_once(&mut app);
        if source_written(&app.world, entity, &mut reader) {
            writes_after_load += 1;
        }
    }
    assert_eq!(
        writes_after_load, 1,
        "NavMeshSource3D must be written once after the loading part mesh finishes loading"
    );

    settle(&mut app);
    assert!(ground(&app, Vec3::new(1.5, 1.0, 1.5)).is_some());
    assert!(ground(&app, Vec3::new(33.5, 1.0, 1.5)).is_some());
}
