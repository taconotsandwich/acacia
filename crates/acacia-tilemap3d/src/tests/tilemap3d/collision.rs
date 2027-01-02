use crate::engine::Tilemap3DHandles;
use acacia_core::engine::{ToGlam, ToScript};
use std::collections::HashMap;

use acacia_app::App;
use acacia_core::{AssetId, BodyType, Entity, Quaternion, Vector3};
use acacia_ecs::world::World;
use acacia_ecs::{Active, With};
use acacia_loader::{AssetServer, Handle};
use acacia_mesh::{Mesh, MeshLoader, cube_mesh, encode_mesh};
use acacia_physics3d::{Collider3D, ColliderShape3D, Rigidbody3D};
use glam::{Affine3A, IVec3, Vec3};

use crate::{
    CellOrientation, ChunkColliderChild, ChunkColliderState, TileBox3D, TileCell3D, TileCollision3D, TileDef3D,
    TileNavigationSource3D, TilePart3D, Tilemap3D, TilemapPlugin3D, Tileset3D, generate_tilemap_3d_colliders_system,
};

const UNIT_BOX: TileCollision3D = TileCollision3D::Box(Some(TileBox3D {
    center: Vec3::ZERO,
    size: Vec3::ONE,
}));

fn app() -> App {
    let mut app = App::new();
    app.add_plugin(TilemapPlugin3D);
    app
}

fn tile(id: u32, mesh: AssetId, collision: TileCollision3D) -> TileDef3D {
    TileDef3D {
        id,
        name: String::new(),
        preview: AssetId::NIL,
        parts: vec![TilePart3D {
            mesh,
            material: AssetId::NIL,
            transform: Affine3A::IDENTITY,
        }],
        collision,
        navigation: TileNavigationSource3D::Collision,
        navigation_area: None,
        shadow_casting_mode: acacia_core::ShadowCastingMode::On,
        properties: HashMap::new(),
        auto_tile: None,
        scene: None,
        draw: true,
    }
}

/// A static-body tilemap of `tiles` with tile 0 at each of `cells`.
fn spawn_tilemap(world: &mut World, tiles: Vec<TileDef3D>, cells: &[IVec3]) -> Entity {
    let tileset = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&tileset);
    acacia_loader::engine::handle_set_loaded(&tileset, Tileset3D::new(tiles).unwrap());
    let mut tilemap = Tilemap3D::new();
    tilemap.set_tileset_handle(tileset);
    for &cell in cells {
        tilemap
            .set_tile(cell.to_script(), TileCell3D::new(0, CellOrientation::IDENTITY))
            .unwrap();
    }
    let entity = world.spawn();
    world.add_component(entity, tilemap);
    world.add_component(entity, Rigidbody3D::default().with_body_type(BodyType::Static));
    entity
}

fn set_cell(world: &mut World, entity: Entity, cell: IVec3, tile: TileCell3D) {
    world
        .get_component_mut::<Tilemap3D>(entity)
        .unwrap()
        .set_tile(cell.to_script(), tile)
        .unwrap();
}

fn child(world: &World, entity: Entity, chunk: IVec3) -> Option<Entity> {
    world
        .get_component::<ChunkColliderState>(entity)
        .expect("the tilemap has collider state")
        .child(chunk)
}

fn trimesh(world: &World, child: Entity) -> (Vec<Vec3>, Vec<[u32; 3]>) {
    match world.get_component::<Collider3D>(child).unwrap().shape() {
        ColliderShape3D::Mesh { vertices, indices } => (vertices.clone().to_glam(), indices.clone()),
        other => panic!("not a trimesh: {other:?}"),
    }
}

/// The volume a closed mesh encloses; negative when its faces point in.
fn signed_volume(vertices: &[Vec3], indices: &[[u32; 3]]) -> f32 {
    indices
        .iter()
        .map(|&[a, b, c]| {
            let [a, b, c] = [a, b, c].map(|index| vertices[index as usize]);
            a.dot(b.cross(c)) / 6.0
        })
        .sum()
}

fn collider_children(world: &World) -> Vec<Entity> {
    let mut children = Vec::new();
    world.query_each::<Entity, Active, With<ChunkColliderChild>>(|entity| children.push(entity));
    children
}

#[test]
fn two_full_box_neighbours_share_no_faces() {
    let mut app = app();
    let world = &mut app.world;
    let entity = spawn_tilemap(world, vec![tile(0, AssetId::new(), UNIT_BOX)], &[IVec3::ZERO, IVec3::X]);
    generate_tilemap_3d_colliders_system(world);

    let child = child(world, entity, IVec3::ZERO).expect("the chunk collides");
    assert_eq!(
        *world.get_component::<ChunkColliderChild>(child).unwrap(),
        ChunkColliderChild { chunk: IVec3::ZERO }
    );
    let (vertices, indices) = trimesh(world, child);
    assert_eq!(indices.len(), 20, "the shared face is dropped from both boxes");
    assert_eq!(vertices.len(), 12, "corners that meet are welded");
    let min = vertices.iter().copied().fold(Vec3::INFINITY, Vec3::min);
    let max = vertices.iter().copied().fold(Vec3::NEG_INFINITY, Vec3::max);
    assert_eq!((min, max), (Vec3::ZERO, Vec3::new(2.0, 1.0, 1.0)));
    assert!(
        (signed_volume(&vertices, &indices) - 2.0).abs() < 1e-5,
        "a closed surface facing out"
    );
}

#[test]
fn editing_one_cell_replaces_only_its_chunk_collider() {
    let mut app = app();
    let world = &mut app.world;
    let far_cell = IVec3::new(16, 0, 0);
    let entity = spawn_tilemap(
        world,
        vec![tile(0, AssetId::new(), UNIT_BOX)],
        &[IVec3::ZERO, IVec3::X, far_cell],
    );
    generate_tilemap_3d_colliders_system(world);
    let (near_chunk, far_chunk) = (IVec3::ZERO, IVec3::X);
    let near = child(world, entity, near_chunk).unwrap();
    let far = child(world, entity, far_chunk).unwrap();
    assert_ne!(near, far, "each chunk owns its own collider");

    set_cell(world, entity, IVec3::X, TileCell3D::EMPTY);
    generate_tilemap_3d_colliders_system(world);
    let rebuilt = child(world, entity, near_chunk).unwrap();
    assert_ne!(rebuilt, near);
    assert!(!world.is_alive(near), "the old near collider is despawned");
    assert_eq!(child(world, entity, far_chunk), Some(far), "the far chunk is untouched");
    assert_eq!(trimesh(world, rebuilt).1.len(), 12);

    generate_tilemap_3d_colliders_system(world);
    assert_eq!(child(world, entity, near_chunk), Some(rebuilt), "nothing changed");

    set_cell(world, entity, far_cell, TileCell3D::EMPTY);
    generate_tilemap_3d_colliders_system(world);
    assert_eq!(child(world, entity, far_chunk), None);
    assert!(!world.is_alive(far), "an emptied chunk has no collider");
    assert_eq!(collider_children(world), vec![rebuilt]);
}

#[test]
fn no_rigidbody_means_no_colliders() {
    let mut app = app();
    let world = &mut app.world;
    let entity = spawn_tilemap(world, vec![tile(0, AssetId::new(), UNIT_BOX)], &[IVec3::ZERO]);
    let body = *world.get_component::<Rigidbody3D>(entity).unwrap();
    world.remove_component::<Rigidbody3D>(entity);
    generate_tilemap_3d_colliders_system(world);
    assert!(world.get_component::<ChunkColliderState>(entity).is_none());
    assert!(collider_children(world).is_empty());

    world.add_component(entity, body);
    generate_tilemap_3d_colliders_system(world);
    let children = collider_children(world);
    assert_eq!(children.len(), 1);

    world.remove_component::<Rigidbody3D>(entity);
    generate_tilemap_3d_colliders_system(world);
    assert!(world.get_component::<ChunkColliderState>(entity).is_none());
    assert!(!world.is_alive(children[0]), "losing the body drops the colliders");
}

#[test]
fn part_meshes_give_box_none_its_bounds_and_mesh_none_its_triangles() {
    let mut app = app();
    let (cube, missing) = (AssetId::new(), AssetId::new());
    {
        let mut server = app.world.resource_mut::<AssetServer>();
        server.register_loader(MeshLoader);
        let bytes = encode_mesh(&cube_mesh()).unwrap();
        server.load_from_bytes::<Mesh>(cube, &bytes);
        server.load_from_bytes::<Mesh>(missing, &bytes);
        acacia_loader::engine::handle_set_missing(&server.get_handle::<Mesh>(missing).unwrap());
    }
    let world = &mut app.world;
    let entity = spawn_tilemap(
        world,
        vec![
            tile(0, cube, TileCollision3D::Box(None)),
            tile(1, cube, TileCollision3D::Mesh(None)),
            tile(2, missing, TileCollision3D::Mesh(None)),
        ],
        &[IVec3::ZERO, IVec3::X],
    );
    set_cell(
        world,
        entity,
        IVec3::new(3, 0, 0),
        TileCell3D::new(1, CellOrientation::IDENTITY),
    );
    set_cell(
        world,
        entity,
        IVec3::new(5, 0, 0),
        TileCell3D::new(2, CellOrientation::IDENTITY),
    );
    generate_tilemap_3d_colliders_system(world);

    let (vertices, indices) = trimesh(world, child(world, entity, IVec3::ZERO).unwrap());
    // Two full boxes (20 triangles over 12 corners) and one welded cube
    // (12 triangles over 8 corners); the missing mesh adds nothing.
    assert_eq!(indices.len(), 32);
    assert_eq!(vertices.len(), 20);
    assert!((signed_volume(&vertices, &indices) - 3.0).abs() < 1e-5);
}

#[test]
fn chunk_colliders_bake_the_tilemap_scale_and_copy_its_collider_settings() {
    let mut app = app();
    let world = &mut app.world;
    let entity = spawn_tilemap(world, vec![tile(0, AssetId::new(), UNIT_BOX)], &[IVec3::ZERO, IVec3::X]);
    world.add_component(
        entity,
        acacia_ecs::Transform3D::identity()
            .with_local_position(Vector3::new(5.0, 0.0, 0.0))
            .with_local_rotation(Quaternion::IDENTITY)
            .with_local_scale(Vector3::new(-2.0, 1.0, 1.0))
            .to_world(),
    );
    let trigger = Collider3D::default()
        .with_shape(ColliderShape3D::Sphere { radius: 0.25 })
        .with_is_trigger(true);
    world.add_component(entity, trigger.clone());
    generate_tilemap_3d_colliders_system(world);

    let first = child(world, entity, IVec3::ZERO).unwrap();
    let (vertices, indices) = trimesh(world, first);
    assert_eq!(indices.len(), 20, "a mirroring scale still drops the shared face");
    let min = vertices.iter().copied().fold(Vec3::INFINITY, Vec3::min);
    assert_eq!(
        min,
        Vec3::new(-4.0, 0.0, 0.0),
        "scale baked in, position left to the body"
    );
    assert!((signed_volume(&vertices, &indices) - 4.0).abs() < 1e-5);
    let mesh = ColliderShape3D::Mesh {
        vertices: vertices.to_script(),
        indices,
    };
    assert_eq!(
        *world.get_component::<Collider3D>(first).unwrap(),
        trigger.with_shape(mesh),
        "the chunk copies every setting but the shape"
    );

    let solid = Collider3D::default();
    world.add_component(entity, solid.clone());
    generate_tilemap_3d_colliders_system(world);
    let second = child(world, entity, IVec3::ZERO).unwrap();
    assert_ne!(second, first, "new collider settings rebuild the chunk");
    let (vertices, indices) = trimesh(world, second);
    assert_eq!(
        *world.get_component::<Collider3D>(second).unwrap(),
        solid.with_shape(ColliderShape3D::Mesh {
            vertices: vertices.to_script(),
            indices
        })
    );
}
