//! A dedicated server simulates the 3D tilemaps its build packed: a tileset
//! brings the meshes its tiles collide and navigate with. The material the
//! tiles draw with is not in a server's catalog.

use std::time::{Duration, Instant};

use acacia_binary::Value;
#[cfg(feature = "acacia-physics3d")]
use acacia_core::engine::ToGlam;
use acacia_core::{Asset, AssetId, AssetState, Vector3Int};
use acacia_loader::catalog::TOML_CATALOG_SCHEMA;
use acacia_loader::{AssetServer, MemoryProvider, TomlCatalog};
use acacia_mesh::{Mesh, cube_mesh, encode_mesh};
use acacia_node::{NODE_FILE_FORMAT, NodeAsset, NodeComponentRegistry};
use acacia_tilemap3d::{CellOrientation, TileCell3D, TileData3D, Tileset3D};
use glam::Vec3;

use super::*;

/// The side of the painted floor in cells, and in world units.
const FLOOR: i32 = 5;

/// Packed assets and the catalog that names them.
struct Pack {
    entries: String,
    provider: MemoryProvider,
}

impl Pack {
    fn add<T: Asset>(&mut self, bytes: Vec<u8>, dependencies: &[AssetId]) -> AssetId {
        let id = AssetId::new();
        let dependencies: Vec<String> = dependencies.iter().map(|id| format!("\"{id}\"")).collect();
        self.entries.push_str(&format!(
            "[[entries]]\nasset_id = \"{id}\"\ntype_name = \"{}\"\ncontent_group = 1\noffset = 0\n\
             compressed_size = {size}\nuncompressed_size = {size}\ndependencies = [{}]\n\
             keys = [\"project://assets/{id}\"]\n",
            T::TYPE_NAME,
            dependencies.join(", "),
            size = bytes.len(),
        ));
        self.provider.insert(id, bytes);
        id
    }

    fn mount(self, app: &mut App) {
        let catalog = format!(
            "schema = {TOML_CATALOG_SCHEMA}\n[[groups]]\nid = 1\nfile = \"level.bin\"\ncompression = \"none\"\n{}",
            self.entries
        );
        let mut server = app.world.resource_mut::<AssetServer>();
        server.add_catalog(TomlCatalog::from_toml(&catalog).unwrap());
        server.add_provider(self.provider);
    }
}

fn table<const N: usize>(fields: [(&str, Value); N]) -> Value {
    Value::Table(
        fields
            .into_iter()
            .map(|(name, value)| (name.to_owned(), value))
            .collect(),
    )
}

/// A tileset whose one tile draws `mesh` and collides with its triangles.
fn tileset(mesh: AssetId) -> Vec<u8> {
    let part = table([
        ("mesh", Value::String(mesh.to_string())),
        ("material", Value::String(AssetId::new().to_string())),
    ]);
    let tile = table([
        ("id", Value::Integer(0)),
        ("collision", Value::String("mesh".to_owned())),
        ("parts", Value::Array(vec![part])),
    ]);
    acacia_binary::binary_value::encode(&table([("tiles", Value::Array(vec![tile]))])).unwrap()
}

fn floor_cells() -> Vec<u8> {
    let mut cells = TileData3D::new();
    for x in 0..FLOOR {
        for z in 0..FLOOR {
            cells
                .set_tile(Vector3Int::new(x, 0, z), TileCell3D::new(0, CellOrientation::IDENTITY))
                .unwrap();
        }
    }
    acacia_tilemap3d::engine::tile_data_3d_to_bytes(&cells).unwrap()
}

/// A level whose one node holds the tilemap and `components`.
fn level(app: &App, tileset: AssetId, cells: AssetId, components: &str) -> Vec<u8> {
    let source = format!(
        "[node_file]\nid = \"{}\"\nname = \"Level\"\nformat_version = {NODE_FILE_FORMAT}\n\
         [[node]]\nid = \"{}\"\nname = \"Floor\"\ndimension = \"3d\"\n\
         [node.components.Tilemap3D]\nTileset = \"{tileset}\"\nTileData = \"{cells}\"\n{components}",
        uuid::Uuid::new_v4(),
        uuid::Uuid::new_v4()
    );
    let authored = acacia_node::parse_node_file(&source).unwrap();
    let registry = app.world.resource::<NodeComponentRegistry>();
    let (baked, issues) = acacia_node::canonicalize::canonicalize_node_components(&authored, &registry);
    assert!(issues.is_empty(), "{issues:?}");
    acacia_node::binary::write::write_binary(&baked).unwrap()
}

/// A server running 3D tilemaps and `package`, one frame after it spawned the
/// level from its pack.
fn server_with_a_floor(package: &str, components: &str) -> App {
    let mut app = composed_without_device(&["acacia-core", package, "acacia-tilemap3d"]);
    let mut pack = Pack {
        entries: String::new(),
        provider: MemoryProvider::new(),
    };
    let mesh = pack.add::<Mesh>(encode_mesh(&cube_mesh()).unwrap(), &[]);
    let tileset = pack.add::<Tileset3D>(tileset(mesh), &[mesh]);
    let cells = pack.add::<TileData3D>(floor_cells(), &[]);
    let level = level(&app, tileset, cells, components);
    let level = pack.add::<NodeAsset>(level, &[tileset, cells]);
    pack.mount(&mut app);

    let file = {
        let server = app.world.resource::<AssetServer>();
        let level = server.load::<NodeAsset>(level);
        let deadline = Instant::now() + Duration::from_secs(5);
        while level.state() == AssetState::Loading {
            assert!(Instant::now() < deadline, "the level load timed out");
            server.process_dependencies();
            std::thread::sleep(Duration::from_millis(1));
        }
        let error = acacia_loader::engine::handle_error(&level);
        level
            .get()
            .unwrap_or_else(|| panic!("the level did not load: {error:?}"))
    };
    acacia_node::load_node_file_into_world(&mut app.world, acacia_node::engine::node_asset_file(&file)).unwrap();
    app.run_once();
    app
}

#[cfg(feature = "acacia-physics3d")]
mod physics3d {
    use acacia_ecs::{Active, With};
    use acacia_physics3d::{Collider3D, ColliderShape3D};
    use acacia_tilemap3d::ChunkColliderChild;

    use super::*;

    #[test]
    fn a_server_collides_with_the_meshes_of_a_packed_tileset() {
        let body = "[node.components.Rigidbody3D]\nbody_type = \"Static\"\n";
        let mut app = server_with_a_floor("acacia-physics3d", body);
        let mut colliders = Vec::new();
        app.world
            .query_each::<&Collider3D, Active, With<ChunkColliderChild>>(|collider| {
                colliders.push(collider.shape().clone());
            });
        let [ColliderShape3D::Mesh { vertices, .. }] = colliders.as_slice() else {
            panic!("the floor is one chunk of tile triangles: {colliders:?}");
        };
        let min = vertices
            .iter()
            .copied()
            .map(ToGlam::to_glam)
            .fold(Vec3::INFINITY, Vec3::min);
        let max = vertices
            .iter()
            .copied()
            .map(ToGlam::to_glam)
            .fold(Vec3::NEG_INFINITY, Vec3::max);
        let side = FLOOR as f32;
        assert_eq!((min, max), (Vec3::ZERO, Vec3::new(side, 1.0, side)));
        app.shutdown().unwrap();
    }
}

#[cfg(feature = "acacia-navigation3d")]
mod navigation3d {
    use acacia_navigation3d::bake::NavMeshBakeSettings3D;
    use acacia_navigation3d::{NavMeshAgent3D, NavigationWorld3D};

    use super::*;

    #[test]
    fn a_server_bakes_a_navmesh_from_the_meshes_of_a_packed_tileset() {
        let mut app = server_with_a_floor("acacia-navigation3d", "");
        let deadline = Instant::now() + Duration::from_secs(5);
        while app
            .world
            .resource::<NavigationWorld3D>()
            .loaded_agent_types()
            .is_empty()
        {
            assert!(Instant::now() < deadline, "dedicated server 3D auto-bake timed out");
            std::thread::sleep(Duration::from_millis(5));
            app.run_once();
        }
        let settings = NavMeshBakeSettings3D::default();
        let side = FLOOR as f32;
        let nav_world = app.world.resource::<NavigationWorld3D>();
        let default_agent = NavMeshAgent3D::default().agent_type_id();
        let query = acacia_navigation3d::engine::query(&nav_world, default_agent).expect("navmesh is loaded");
        let ground = |x: f32| query.find_nearest_poly(Vec3::new(x, 1.0, side / 2.0), Vec3::new(0.1, 0.5, 0.1));
        let (_, at) = ground(side / 2.0).expect("the floor is walkable");
        assert!((at.y - 1.0).abs() <= settings.cell_height(), "{at}");
        assert!(ground(side + 1.0).is_none(), "the navmesh ends with the floor");
        drop(nav_world);
        app.shutdown().unwrap();
    }
}
