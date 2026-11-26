//! The 2D gravity FFI case, which needs a live physics world.
//!
//! `acacia_physics_2d_set_gravity` creates world 0 on demand and therefore
//! mints a backend, so this case builds its world over the Rapier backend. The
//! backend is a dev-dependency of this crate only, so acacia-physics2d itself
//! still never depends on its backend.

use acacia_ecs::World;
use acacia_physics2d::resources::PhysicsWorlds2D;
use acacia_physics2d::{PhysicsBackend2D, PhysicsConfig2D};
use acacia_physics2d_ffi::gravity::{acacia_physics_2d_get_gravity, acacia_physics_2d_set_gravity};
use acacia_physics2d_rapier::RapierBackend2D;
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::{FfiVec2, StatusCode};
use glam::Vec2;

fn setup_world() -> World {
    let mut world = World::new();
    world.insert_resource(PhysicsWorlds2D::from_backend_factory(
        std::sync::Arc::new(|_gravity: Vec2| -> Box<dyn PhysicsBackend2D> {
            Box::new(RapierBackend2D::new())
        }),
        Vec2::new(0.0, -9.81),
    ));
    world.insert_resource(PhysicsConfig2D::default());
    world
}

#[test]
fn gravity_get_set_default_world() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let new_gravity = FfiVec2 { x: 0.0, y: -42.0 };
        assert_eq!(
            acacia_physics_2d_set_gravity(0, Some(&new_gravity)),
            StatusCode::Ok
        );
        let mut out = FfiVec2 { x: 0.0, y: 0.0 };
        assert_eq!(
            acacia_physics_2d_get_gravity(0, Out::from(&mut out)),
            StatusCode::Ok
        );
        assert_eq!(out.y, -42.0);
    })
    .expect("no world is bound");
}
