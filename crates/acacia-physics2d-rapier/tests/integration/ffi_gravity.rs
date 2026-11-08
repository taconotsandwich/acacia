//! The 2D gravity FFI case, which needs a live physics world.
//!
//! `acacia-physics2d` owns this entry point and tests the rest of its FFI in
//! its own `tests/integration/main.rs`, but `acacia_physics_2d_set_gravity`
//! creates world 0 on demand and therefore mints a backend. The backend crate
//! already depends on `acacia-physics2d` normally, so hosting the case here
//! costs no new dependency edge -- the reverse (a dev-dependency from the API
//! crate onto its backend) would reintroduce exactly the cycle shape the
//! physics API crates were split to remove.

use acacia_ecs::World;
use acacia_physics2d::ffi::gravity::{
    acacia_physics_2d_get_gravity, acacia_physics_2d_set_gravity,
};
use acacia_physics2d::resources::PhysicsWorlds2D;
use acacia_physics2d::{PhysicsBackend2D, PhysicsConfig2D};
use acacia_physics2d_rapier::RapierBackend2D;
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::{FfiVec2, StatusCode};
use glam::Vec2;
use std::mem::MaybeUninit;

/// Calls an export with one output slot and returns what it wrote on `Ok`.
fn written<T>(call: impl FnOnce(Out<'_, T>) -> StatusCode) -> Result<T, StatusCode> {
    let mut slot = MaybeUninit::uninit();
    match call(Some(&mut slot)) {
        // SAFETY: the physics2d exports write their output before returning Ok.
        StatusCode::Ok => Ok(unsafe { slot.assume_init() }),
        status => Err(status),
    }
}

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
        let out = written(|out| acacia_physics_2d_get_gravity(0, out)).expect("gravity reads back");
        assert_eq!(out.y, -42.0);
    })
    .expect("no world is bound");
}
