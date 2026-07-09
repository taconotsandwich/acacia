use acacia_physics3d::{PhysicsDebugConfig3D, PhysicsDebugFlags3D};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::StatusCode;

#[no_mangle]
pub extern "C" fn acacia_physics_debug_set_enabled(enabled: u8) -> StatusCode {
    match with_world_mut(
        |world| match world.get_resource_mut::<PhysicsDebugConfig3D>() {
            Some(config) => {
                config.enabled = enabled != 0;
                StatusCode::Ok
            }
            None => {
                set_last_error("PhysicsDebugConfig resource not found");
                StatusCode::InternalError
            }
        },
    ) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

#[no_mangle]
pub extern "C" fn acacia_physics_debug_set_flags(flags: u32) -> StatusCode {
    match with_world_mut(
        |world| match world.get_resource_mut::<PhysicsDebugConfig3D>() {
            Some(config) => {
                config.flags = PhysicsDebugFlags3D::from_bits_truncate(flags);
                StatusCode::Ok
            }
            None => {
                set_last_error("PhysicsDebugConfig resource not found");
                StatusCode::InternalError
            }
        },
    ) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

#[cfg(test)]
mod tests {
    use acacia_ecs::World;

    use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};

    use super::*;

    #[test]
    fn set_enabled_no_world_returns_error() {
        clear_world_ptr();
        let status = acacia_physics_debug_set_enabled(1);
        assert_eq!(status, StatusCode::InternalError);
    }

    #[test]
    fn set_flags_no_world_returns_error() {
        clear_world_ptr();
        let status = acacia_physics_debug_set_flags(0xFF);
        assert_eq!(status, StatusCode::InternalError);
    }

    #[test]
    fn set_enabled_with_resource() {
        let mut world = World::new();
        world.insert_resource(PhysicsDebugConfig3D::default());
        set_world_ptr(&mut world as *mut World);

        assert!(!world.resource::<PhysicsDebugConfig3D>().enabled);

        let status = acacia_physics_debug_set_enabled(1);
        assert_eq!(status, StatusCode::Ok);
        assert!(world.resource::<PhysicsDebugConfig3D>().enabled);

        let status = acacia_physics_debug_set_enabled(0);
        assert_eq!(status, StatusCode::Ok);
        assert!(!world.resource::<PhysicsDebugConfig3D>().enabled);

        clear_world_ptr();
    }

    #[test]
    fn set_flags_with_resource() {
        let mut world = World::new();
        world.insert_resource(PhysicsDebugConfig3D::default());
        set_world_ptr(&mut world as *mut World);

        let flags_bits =
            (PhysicsDebugFlags3D::COLLIDER_SHAPES | PhysicsDebugFlags3D::CONTACT_POINTS).bits();
        let status = acacia_physics_debug_set_flags(flags_bits);
        assert_eq!(status, StatusCode::Ok);

        let config = world.resource::<PhysicsDebugConfig3D>();
        assert!(config.flags.contains(PhysicsDebugFlags3D::COLLIDER_SHAPES));
        assert!(config.flags.contains(PhysicsDebugFlags3D::CONTACT_POINTS));
        assert!(!config.flags.contains(PhysicsDebugFlags3D::JOINT_ANCHORS));

        clear_world_ptr();
    }

    #[test]
    fn set_enabled_without_resource_returns_error() {
        let mut world = World::new();
        set_world_ptr(&mut world as *mut World);

        let status = acacia_physics_debug_set_enabled(1);
        assert_eq!(status, StatusCode::InternalError);

        clear_world_ptr();
    }
}
