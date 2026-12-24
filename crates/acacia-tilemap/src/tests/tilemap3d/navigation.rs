use std::collections::HashMap;
use std::ops::RangeInclusive;
use std::sync::Arc;

use acacia_app::App;
use acacia_core::{AssetId, Entity};
use acacia_ecs::transform3d::WorldTransform3D;
use acacia_ecs::world::World;
use acacia_loader::{AssetServer, Handle};
use acacia_mesh::{Mesh, MeshLoader, cube_mesh, encode_mesh};
use acacia_navigation::agent_type::AgentType;
use acacia_navigation3d::NavMeshQuery3D;
use acacia_navigation3d::bake::{BakeError3D, NavMeshBakeSettings3D, NavMeshBuilder3D};
use glam::{Affine3A, IVec3, Quat, Vec3};

use crate::tilemap3d::{
    CellOrientation, TileBox3D, TileCell3D, TileCollision3D, TileDef3D, TileNavigationSource3D, TilePart3D, Tilemap3D,
    TilemapPlugin3D, Tileset3D, add_tilemap_3d_navigation_surfaces,
};

const UNIT_BOX: TileCollision3D = TileCollision3D::Box(Some(TileBox3D {
    center: Vec3::ZERO,
    size: Vec3::ONE,
}));

fn app() -> App {
    let mut app = App::new();
    app.add_plugin(TilemapPlugin3D);
    app.world.register_component::<WorldTransform3D>("WorldTransform3D");
    app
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
        casts_shadows: true,
        properties: HashMap::new(),
    }
}

/// A tilemap of `tiles` at `position` with each `(cell, tile id)` painted.
fn spawn_tilemap(world: &mut World, position: Vec3, tiles: Vec<TileDef3D>, cells: &[(IVec3, u32)]) -> Entity {
    let tileset = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&tileset);
    acacia_loader::engine::handle_set_loaded(&tileset, Tileset3D::new(tiles).unwrap());
    let mut tilemap = Tilemap3D::new();
    tilemap.set_tileset(tileset);
    for &(cell, id) in cells {
        tilemap
            .set_tile(cell, TileCell3D::new(id, CellOrientation::IDENTITY))
            .unwrap();
    }
    let entity = world.spawn();
    world.add_component(entity, tilemap);
    world.add_component(
        entity,
        acacia_ecs::Transform3D::identity()
            .with_local_position(position)
            .with_local_rotation(Quat::IDENTITY)
            .with_local_scale(Vec3::ONE)
            .to_world(),
    );
    entity
}

/// The cells `x` in `xs` and `z` in `zs` at y = 0, painted with tile `id`.
fn floor(xs: RangeInclusive<i32>, zs: RangeInclusive<i32>, id: u32) -> Vec<(IVec3, u32)> {
    xs.flat_map(|x| zs.clone().map(move |z| (IVec3::new(x, 0, z), id)))
        .collect()
}

fn surfaces(world: &World) -> NavMeshBuilder3D {
    let mut builder = NavMeshBuilder3D::new();
    add_tilemap_3d_navigation_surfaces(&mut builder, world);
    builder
}

fn agent() -> AgentType {
    AgentType {
        radius: 0.25,
        ..AgentType::default()
    }
}

fn settings() -> NavMeshBakeSettings3D {
    NavMeshBakeSettings3D {
        cell_size: 0.25,
        cell_height: 0.1,
        min_region_area: 2,
        merge_region_area: 4,
        ..NavMeshBakeSettings3D::default()
    }
}

fn bake(world: &World) -> NavMeshQuery3D {
    let nav_mesh =
        acacia_navigation3d::engine::builder_bake(&surfaces(world), &agent(), &settings()).expect("the tilemap bakes");
    NavMeshQuery3D::new(Arc::new(nav_mesh))
}

/// The navmesh point under `point`, if the navmesh reaches it.
fn ground(query: &NavMeshQuery3D, point: Vec3) -> Option<Vec3> {
    query
        .find_nearest_poly(point, Vec3::new(0.1, 0.5, 0.1))
        .map(|(_, at)| at)
}

#[test]
fn painted_floor_bakes_a_walkable_nav_mesh_with_a_hole_at_an_erased_cell() {
    let mut app = app();
    let world = &mut app.world;
    // A 7x7 floor of unit boxes over four chunks, its top at y = 1.
    let origin = Vec3::new(10.0, 2.0, -5.0);
    let tiles = vec![tile(0, UNIT_BOX, TileNavigationSource3D::Collision)];
    let entity = spawn_tilemap(world, origin, tiles, &floor(-3..=3, -3..=3, 0));
    world
        .get_component_mut::<Tilemap3D>(entity)
        .unwrap()
        .set_tile(IVec3::ZERO, TileCell3D::EMPTY)
        .unwrap();

    let query = bake(world);
    let walkable = ground(&query, origin + Vec3::new(2.5, 1.0, 2.5)).expect("the floor top is walkable in world space");
    assert!((walkable.y - (origin.y + 1.0)).abs() < 0.25, "{walkable}");
    assert!(
        ground(&query, origin + Vec3::new(0.5, 1.0, 0.5)).is_none(),
        "the erased cell is a hole"
    );
}

#[test]
fn navigation_none_tiles_add_no_surface() {
    // Alone, navigation none tiles give the bake nothing.
    let mut alone = app();
    let tiles = vec![tile(0, UNIT_BOX, TileNavigationSource3D::None)];
    spawn_tilemap(&mut alone.world, Vec3::ZERO, tiles, &floor(0..=2, 0..=2, 0));
    assert!(matches!(
        acacia_navigation3d::engine::builder_bake(&surfaces(&alone.world), &agent(), &settings()),
        Err(BakeError3D::NoGeometry)
    ));

    let mut app = app();
    let world = &mut app.world;
    let tiles = vec![
        tile(0, UNIT_BOX, TileNavigationSource3D::Collision),
        tile(1, UNIT_BOX, TileNavigationSource3D::None),
    ];
    let mut cells = floor(-4..=-1, -1..=1, 0);
    cells.extend(floor(1..=4, -1..=1, 1));
    spawn_tilemap(world, Vec3::ZERO, tiles, &cells);

    let query = bake(world);
    assert!(ground(&query, Vec3::new(-2.0, 1.0, 0.5)).is_some());
    assert!(
        ground(&query, Vec3::new(3.0, 1.0, 0.5)).is_none(),
        "navigation none tiles bake nothing"
    );
}

#[test]
fn mesh_tiles_bake_their_render_meshes_into_their_area() {
    let mut app = app();
    let cube = AssetId::new();
    {
        let mut server = app.world.resource_mut::<AssetServer>();
        server.register_loader(MeshLoader);
        server.load_from_bytes::<Mesh>(cube, &encode_mesh(&cube_mesh()).unwrap());
    }
    let world = &mut app.world;
    // No collision, so only the render meshes can give the floor.
    let mut floor_tile = tile(0, TileCollision3D::None, TileNavigationSource3D::Mesh);
    floor_tile.parts.push(TilePart3D {
        mesh: cube,
        material: AssetId::NIL,
        transform: Affine3A::IDENTITY,
    });
    floor_tile.navigation_area = Some(3);
    spawn_tilemap(world, Vec3::ZERO, vec![floor_tile], &floor(-2..=2, -2..=2, 0));

    let query = bake(world);
    let walkable = ground(&query, Vec3::new(0.5, 1.0, 0.5)).expect("the cube tops are walkable");
    assert!((walkable.y - 1.0).abs() < 0.25, "{walkable}");
    let polygons = query.nav_mesh().polygons();
    assert!(!polygons.is_empty());
    assert!(polygons.iter().all(|polygon| polygon.area == 3));
}
