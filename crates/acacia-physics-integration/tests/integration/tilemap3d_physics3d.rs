//! Tilemap3D chunk colliders reach rapier through the static body on the
//! tilemap entity: a painted floor holds a ball up and an erased cell lets
//! it through.

use acacia_core::engine::ToScript;
use acacia_tilemap3d::engine::Tilemap3DHandles;
use std::collections::HashMap;

use acacia_app::App;
use acacia_core::{AssetId, BodyType, Entity, Quaternion, Vector3, Vector3Int};
use acacia_ecs::{Transform3D, WorldTransform3D};
use acacia_loader::Handle;
use acacia_physics3d::{Collider3D, ColliderShape3D, Rigidbody3D};
use acacia_physics3d_rapier::PhysicsPlugin3D;
use acacia_tilemap3d::{
    CellOrientation, TileBox3D, TileCell3D, TileCollision3D, TileDef3D, TileNavigationSource3D, TilePart3D, Tilemap3D,
    TilemapPlugin3D, Tileset3D,
};
use glam::{Affine3A, Vec3};

const RADIUS: f32 = 0.25;

fn at(position: Vec3) -> (Transform3D, WorldTransform3D) {
    (
        Transform3D::identity()
            .with_local_position(position.to_script())
            .with_local_rotation(Quaternion::IDENTITY)
            .with_local_scale(Vector3::ONE),
        acacia_ecs::Transform3D::identity()
            .with_local_position(position.to_script())
            .with_local_rotation(Quaternion::IDENTITY)
            .with_local_scale(Vector3::ONE)
            .to_world(),
    )
}

fn spawn_at(app: &mut App, position: Vec3) -> Entity {
    let entity = app.world.spawn();
    let (local, global) = at(position);
    app.world.add_component(entity, local);
    app.world.add_component(entity, global);
    entity
}

fn floor_tileset() -> Handle<Tileset3D> {
    let tileset = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&tileset);
    acacia_loader::engine::handle_set_loaded(
        &tileset,
        acacia_tilemap3d::engine::new_tileset_3d(vec![TileDef3D {
            id: 0,
            name: String::new(),
            preview: AssetId::NIL,
            parts: vec![TilePart3D {
                mesh: AssetId::new(),
                material: AssetId::NIL,
                transform: Affine3A::IDENTITY,
            }],
            collision: TileCollision3D::Box(Some(TileBox3D {
                center: Vec3::ZERO,
                size: Vec3::ONE,
            })),
            navigation: TileNavigationSource3D::Collision,
            navigation_area: None,
            shadow_casting_mode: acacia_core::ShadowCastingMode::On,
            properties: HashMap::new(),
            auto_tile: None,
            scene: None,
            draw: true,
        }])
        .unwrap(),
    );
    tileset
}

fn height(app: &App, entity: Entity) -> f32 {
    app.world
        .get_component::<WorldTransform3D>(entity)
        .expect("the ball has a transform")
        .position()
        .y
}

#[test]
fn a_ball_rests_on_a_painted_floor_and_falls_through_an_erased_cell() {
    let mut app = App::new();
    app.add_plugin(acacia_node::NodePlugin);
    app.add_plugin(PhysicsPlugin3D);
    app.add_plugin(TilemapPlugin3D);

    // A 3x3 floor of unit boxes over four chunks; the cells at y = 0 span
    // y in [0, 1].
    let mut tilemap = Tilemap3D::new();
    tilemap.set_tileset_handle(floor_tileset());
    for x in -1..=1 {
        for z in -1..=1 {
            tilemap
                .set_tile(Vector3Int::new(x, 0, z), TileCell3D::new(0, CellOrientation::IDENTITY))
                .unwrap();
        }
    }
    let floor = spawn_at(&mut app, Vec3::ZERO);
    app.world.add_component(floor, tilemap);
    app.world
        .add_component(floor, Rigidbody3D::default().with_body_type(BodyType::Static));

    // Over the middle of cell (0, 0, 0).
    let ball = spawn_at(&mut app, Vec3::new(0.5, 3.0, 0.5));
    app.world
        .add_component(ball, Rigidbody3D::default().with_body_type(BodyType::Dynamic));
    app.world.add_component(
        ball,
        Collider3D::default()
            .with_shape(ColliderShape3D::sphere(RADIUS))
            .unwrap(),
    );

    // Three seconds at one 1/60 s physics step per frame.
    for _ in 0..180 {
        app.update();
    }
    let resting = height(&app, ball);
    assert!(
        (resting - (1.0 + RADIUS)).abs() < 0.05,
        "the ball rests on the floor top, y = {resting}"
    );

    app.world
        .get_component_mut::<Tilemap3D>(floor)
        .unwrap()
        .set_tile(Vector3Int::ZERO, TileCell3D::EMPTY)
        .unwrap();
    for _ in 0..120 {
        app.update();
    }
    let fallen = height(&app, ball);
    assert!(fallen < 0.0, "the ball falls through the erased cell, y = {fallen}");
}
