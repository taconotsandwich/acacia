use acacia_loader::catalog::TOML_CATALOG_SCHEMA as FIXTURE_CATALOG_SCHEMA;

use std::collections::HashMap;
use std::time::{Duration, Instant};

use acacia_core::AssetState;
use acacia_core::{Asset, AssetId, Entity};
use acacia_ecs::world::World;
use acacia_loader::{AssetServer, Handle, MemoryProvider, TomlCatalog};
use acacia_mesh::{Mesh, MeshLoader, cube_mesh, encode_mesh};
use acacia_render3d::{StaticInstanceBatches, StaticInstanceOwner};
use glam::{Affine3A, IVec3, Vec3};

use crate::tilemap3d::{
    CellOrientation, TileCell3D, TileCollision3D, TileDef3D, TileNavigationSource3D, TilePart3D, Tilemap3D,
    Tilemap3DRenderCache, Tileset3D, build_tilemap_3d_batches_system,
};

fn mesh_server(meshes: &[AssetId]) -> AssetServer {
    let bytes = encode_mesh(&cube_mesh()).unwrap();
    let mut catalog = format!(
        "schema = {FIXTURE_CATALOG_SCHEMA}\n\n[[groups]]\nid = 1\nfile = \"meshes.bin\"\ncompression = \"none\"\n"
    );
    let mut provider = MemoryProvider::new();
    for (index, id) in meshes.iter().enumerate() {
        catalog.push_str(&format!(
            "\n[[entries]]\nasset_id = \"{id}\"\ntype_name = \"{}\"\ncontent_group = 1\n\
             offset = 0\ncompressed_size = {len}\nuncompressed_size = {len}\n\
             dependencies = []\nkeys = [\"project://assets/mesh{index}.mesh\"]\n",
            Mesh::TYPE_NAME,
            len = bytes.len(),
        ));
        provider.insert(*id, bytes.clone());
    }
    let mut server = AssetServer::new();
    server.register_loader(MeshLoader);
    server.add_catalog(TomlCatalog::from_toml(&catalog).unwrap());
    server.add_provider(provider);
    for &id in meshes {
        let handle = server.load::<Mesh>(id);
        let deadline = Instant::now() + Duration::from_secs(5);
        while handle.state() == AssetState::Loading {
            assert!(Instant::now() < deadline, "mesh load timed out");
            server.process_dependencies();
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(
            handle.state(),
            AssetState::Loaded,
            "{:?}",
            acacia_loader::engine::handle_error(&handle)
        );
    }
    server
}

fn tile(id: u32, mesh: AssetId, material: AssetId) -> TileDef3D {
    TileDef3D {
        id,
        name: String::new(),
        preview: AssetId::NIL,
        parts: vec![TilePart3D {
            mesh,
            material,
            transform: Affine3A::IDENTITY,
        }],
        collision: TileCollision3D::Box(None),
        navigation: TileNavigationSource3D::Collision,
        navigation_area: None,
        casts_shadows: true,
        properties: HashMap::new(),
    }
}

fn owner(world: &World, entity: Entity, key: IVec3) -> StaticInstanceOwner {
    world
        .resource::<Tilemap3DRenderCache>()
        .owner(entity, key)
        .expect("the chunk was built")
}

/// Every queued batch in owner order, as (mesh, instance count). Without a
/// GPU nothing uploads, so each owner lists exactly its latest insert.
fn drawn(world: &World) -> Vec<(AssetId, u32)> {
    world
        .resource::<StaticInstanceBatches>()
        .batches()
        .map(|batch| (batch.mesh.id(), batch.range.count))
        .collect()
}

#[test]
fn editing_one_cell_rebuilds_only_its_chunk_batch() {
    let (floor_mesh, wall_mesh, material) = (AssetId::new(), AssetId::new(), AssetId::new());
    let mut world = World::new();
    world.register_component::<Tilemap3D>("Tilemap3D");
    world.insert_resource(StaticInstanceBatches::new());
    world.insert_resource(mesh_server(&[floor_mesh, wall_mesh]));

    let tileset = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&tileset);
    acacia_loader::engine::handle_set_loaded(
        &tileset,
        Tileset3D::new(vec![tile(0, floor_mesh, material), tile(1, wall_mesh, material)]).unwrap(),
    );
    let mut tilemap = Tilemap3D::new();
    tilemap.set_tileset(tileset);
    for (x, z) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
        tilemap
            .set_tile(IVec3::new(x, 0, z), TileCell3D::new(0, CellOrientation::IDENTITY))
            .unwrap();
    }
    let turned = CellOrientation::new(5).unwrap();
    tilemap
        .set_tile(IVec3::new(16, 0, 0), TileCell3D::new(1, turned))
        .unwrap();
    let entity = world.spawn();
    world.add_component(entity, tilemap);

    build_tilemap_3d_batches_system(&mut world);
    let (near, far) = (IVec3::ZERO, IVec3::X);
    let (near_owner, far_owner) = (owner(&world, entity, near), owner(&world, entity, far));
    assert_ne!(near_owner, far_owner, "each chunk owns its own batches");
    assert_eq!(world.resource::<StaticInstanceBatches>().len(), 2);
    assert_eq!(
        drawn(&world),
        vec![(floor_mesh, 4), (wall_mesh, 1)],
        "one batch per (tile, part) per chunk"
    );
    {
        let batches = world.resource::<StaticInstanceBatches>();
        let wall = batches.batches().find(|batch| batch.mesh.id() == wall_mesh).unwrap();
        let centre = Vec3::new(16.5, 0.5, 0.5);
        let bounds_centre = wall.bounds.center();
        assert!(bounds_centre.abs_diff_eq(centre, 1e-5), "{bounds_centre}");
    }

    // A rebuilt chunk drops the batch of a mesh that went missing, so the
    // far chunk keeping its batch shows it was not rebuilt.
    acacia_loader::engine::handle_set_missing(&world.resource::<AssetServer>().get_handle::<Mesh>(wall_mesh).unwrap());
    let far_revision = world.resource::<Tilemap3DRenderCache>().built_revision(entity, far);
    world
        .get_component_mut::<Tilemap3D>(entity)
        .unwrap()
        .set_tile(IVec3::new(1, 0, 1), TileCell3D::EMPTY)
        .unwrap();
    build_tilemap_3d_batches_system(&mut world);
    {
        let cache = world.resource::<Tilemap3DRenderCache>();
        assert_eq!(cache.owner(entity, near), Some(near_owner), "the owner key is stable");
        assert_eq!(cache.built_revision(entity, far), far_revision);
    }
    assert_eq!(drawn(&world), vec![(floor_mesh, 3), (wall_mesh, 1)]);
    assert!(world.resource::<StaticInstanceBatches>().contains(far_owner));

    world
        .get_component_mut::<Tilemap3D>(entity)
        .unwrap()
        .set_tile(IVec3::new(17, 0, 0), TileCell3D::new(1, turned))
        .unwrap();
    build_tilemap_3d_batches_system(&mut world);
    assert!(
        !world.resource::<StaticInstanceBatches>().contains(far_owner),
        "a chunk with nothing to draw has no entry"
    );
    assert_eq!(drawn(&world), vec![(floor_mesh, 3)]);
    assert_eq!(world.resource::<Tilemap3DRenderCache>().owner(entity, far), None);

    assert!(world.despawn(entity));
    build_tilemap_3d_batches_system(&mut world);
    assert!(world.resource::<StaticInstanceBatches>().is_empty());
}

#[test]
fn tilemap_render_plugin_installs_cache_once_and_runs_batch_system() {
    use acacia_app::App;

    use crate::tilemap3d::TilemapRenderPlugin3D;

    let mut app = App::new();
    app.add_plugin(TilemapRenderPlugin3D);
    app.add_plugin(TilemapRenderPlugin3D);
    assert!(app.world.get_resource::<Tilemap3DRenderCache>().is_some());

    app.world.register_component::<Tilemap3D>("Tilemap3D");
    app.world.insert_resource(StaticInstanceBatches::new());
    app.update();
}

#[test]
fn chunk_instances_carry_world_bounds_center_and_radius() {
    let (mesh, material) = (AssetId::new(), AssetId::new());
    let mut world = World::new();
    world.register_component::<Tilemap3D>("Tilemap3D");
    world.insert_resource(StaticInstanceBatches::new());
    world.insert_resource(mesh_server(&[mesh]));

    let tileset = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&tileset);
    acacia_loader::engine::handle_set_loaded(&tileset, Tileset3D::new(vec![tile(0, mesh, material)]).unwrap());
    let mut tilemap = Tilemap3D::new();
    tilemap.set_tileset(tileset);
    tilemap
        .set_tile(IVec3::new(1, 0, 0), TileCell3D::new(0, CellOrientation::IDENTITY))
        .unwrap();
    let entity = world.spawn();
    world.add_component(entity, tilemap);

    build_tilemap_3d_batches_system(&mut world);

    let mut table = acacia_render3d::InstanceTable::new();
    world.resource_mut::<StaticInstanceBatches>().upload(&mut table, |_| 1);
    assert_eq!(table.records().len(), 1);
    let record = table.record(0);
    let expected_center = Vec3::new(1.5, 0.5, 0.5);
    let expected_radius = Vec3::splat(0.5).length();
    assert!(
        Vec3::from_array(record.bounds_center).abs_diff_eq(expected_center, 1e-5),
        "center={:?}",
        record.bounds_center
    );
    assert!(
        (record.bounds_radius - expected_radius).abs() < 1e-5,
        "radius={}",
        record.bounds_radius
    );
}
