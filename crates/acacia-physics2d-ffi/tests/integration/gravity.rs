//! The 2D gravity FFI case, which needs a live physics world.
//!
//! `acacia_physics2d_set_gravity` creates world 0 on demand and therefore
//! mints a backend, so this case builds its world over the Rapier backend. The
//! backend is a dev-dependency of this crate only, so acacia-physics2d itself
//! still never depends on its backend.

use acacia_core::{BodyType, Entity};
use acacia_ecs::World;
use acacia_physics2d::components::WorldId2D;
use acacia_physics2d::resources::PhysicsWorlds2D;
use acacia_physics2d::{Collider2D, ColliderProps2D, PhysicsBackend2D, PhysicsConfig2D, Rigidbody2D};
use acacia_physics2d_ffi::ffi_types::{
    FfiPhysicsQuery2DFfi as FfiPhysicsQuery2D, FfiRaycastHit2DFfi as FfiRaycastHit2D,
};
use acacia_physics2d_ffi::gravity::{acacia_physics2d_get_gravity, acacia_physics2d_set_gravity};
use acacia_physics2d_ffi::queries::{acacia_physics2d_point_inside, acacia_physics2d_raycast};
use acacia_physics2d_rapier::RapierBackend2D;
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::{FfiBool, FfiEntity, FfiVec2, StatusCode};
use glam::Vec2;

fn setup_world() -> World {
    let mut world = World::new();
    world.insert_resource(PhysicsWorlds2D::from_backend_factory(
        std::sync::Arc::new(|_gravity: Vec2| -> Box<dyn PhysicsBackend2D> { Box::new(RapierBackend2D::new()) }),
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
        assert_eq!(acacia_physics2d_set_gravity(0, Some(&new_gravity)), StatusCode::Ok);
        let mut out = FfiVec2 { x: 0.0, y: 0.0 };
        assert_eq!(acacia_physics2d_get_gravity(0, Out::from(&mut out)), StatusCode::Ok);
        assert_eq!(out.y, -42.0);
    })
    .expect("no world is bound");
}

#[test]
fn query_2d_trigger_mode_only_hits_trigger_and_skips_solid() {
    let mut world = setup_world();
    let solid = Entity::new(10, 1);
    let trigger = Entity::new(11, 1);
    {
        let worlds = world.resource_mut::<PhysicsWorlds2D>();
        let pw = worlds.get_or_default(WorldId2D(0));
        let static_rb = Rigidbody2D {
            body_type: BodyType::Static,
            ..Default::default()
        };
        let circle = Collider2D::circle(1.0);
        let trigger_props = ColliderProps2D {
            is_trigger: true,
            ..Default::default()
        };
        pw.sync_entity(solid, &static_rb, Vec2::new(3.0, 0.0), 0.0, Some(&circle), None);
        pw.sync_entity(
            trigger,
            &static_rb,
            Vec2::new(7.0, 0.0),
            0.0,
            Some(&circle),
            Some(&trigger_props),
        );
        pw.step(1.0 / 60.0);
    }

    enter_world(&mut world, |_| {
        let query = FfiPhysicsQuery2D {
            layer_mask: u32::MAX,
            trigger_mode: 3,
            has_ignore: 0,
            reserved0: 0,
            reserved1: 0,
            ignore_entity: 0,
        };
        let mut hit = FfiRaycastHit2D {
            point: Vec2::ZERO,
            normal: Vec2::ZERO,
            distance: 0.0,
            _padding: 0,
            entity: 0,
        };
        let did_hit = acacia_physics2d_raycast(
            0,
            FfiVec2 { x: 0.0, y: 0.0 },
            FfiVec2 { x: 1.0, y: 0.0 },
            20.0,
            query,
            Out::from(&mut hit),
        );
        assert_eq!(did_hit, FfiBool::TRUE);
        assert_eq!(Entity::from(FfiEntity(hit.entity)), trigger);

        let mut buf = [FfiEntity(0); 4];
        // SAFETY: `buf` has 4 writable slots.
        let solid_count =
            unsafe { acacia_physics2d_point_inside(0, FfiVec2 { x: 3.0, y: 0.0 }, query, buf.as_mut_ptr(), 4) };
        assert_eq!(solid_count, 0);

        // SAFETY: `buf` has 4 writable slots.
        let trigger_count =
            unsafe { acacia_physics2d_point_inside(0, FfiVec2 { x: 7.0, y: 0.0 }, query, buf.as_mut_ptr(), 4) };
        assert_eq!(trigger_count, 1);
        assert_eq!(Entity::from(buf[0]), trigger);
    })
    .expect("no world is bound");
}
