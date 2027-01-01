use super::*;

#[cfg(test)]
mod cases {
    use acacia_core::engine::{ToGlam, ToScript};
    use acacia_ecs::world::World;

    use super::*;
    use acacia_ffi_abi::{Out, out_value};
    use acacia_scripting_core::FfiVec3;
    use acacia_scripting_core::error_buffer::peek_last_error;
    use acacia_scripting_core::ffi::entity::acacia_entity_create;
    use acacia_scripting_core::ffi::world_ptr::{cross_world, enter_world};

    fn setup_world() -> World {
        let mut world = World::new();
        world.register_component::<acacia_render3d::Camera3D>("Camera3D");
        world.register_component::<acacia_ecs::WorldTransform3D>("WorldTransform3D");
        world
    }

    include!("layout_and_access.rs");
    include!("main_camera.rs");
    include!("projection.rs");
    include!("deferred.rs");
    include!("lens.rs");
    include!("exposure.rs");
    include!("convergence.rs");
    include!("cut.rs");
    include!("buffers.rs");
}
