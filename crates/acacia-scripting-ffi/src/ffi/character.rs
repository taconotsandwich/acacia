use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::script_commands;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::{FfiEntity, FfiVec3};

use acacia_physics::{CharacterController3D, CharacterMotionBuffer};

/// Queue a character motion. The actual movement happens during the Update phase
/// when the `character_move` system runs.
#[no_mangle]
pub extern "C" fn acacia_character_controller3d_move(
    entity: FfiEntity,
    x: f32,
    y: f32,
    z: f32,
) -> StatusCode {
    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_resource_mut::<CharacterMotionBuffer>() {
            Some(buffer) => {
                buffer.add_motion(e, glam::Vec3::new(x, y, z));
                StatusCode::Ok
            }
            None => {
                set_last_error("CharacterMotionBuffer resource not found");
                StatusCode::InternalError
            }
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Read whether the character is grounded.
///
/// # Safety
///
/// `out` must point to a valid, writable `u8`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_character_controller3d_get_is_grounded(
    entity: FfiEntity,
    out: *mut u8,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component::<CharacterController3D>(e) {
            Some(cc) => {
                unsafe { *out = if cc.is_grounded { 1 } else { 0 } };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no CharacterController3D");
                StatusCode::ComponentNotFound
            }
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Read the ground normal of the character.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiVec3`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_character_controller3d_get_ground_normal(
    entity: FfiEntity,
    out: *mut FfiVec3,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component::<CharacterController3D>(e) {
            Some(cc) => {
                unsafe { *out = FfiVec3::from(cc.ground_normal) };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no CharacterController3D");
                StatusCode::ComponentNotFound
            }
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Read the velocity of the character (displacement from last frame).
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiVec3`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_character_controller3d_get_velocity(
    entity: FfiEntity,
    out: *mut FfiVec3,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component::<CharacterController3D>(e) {
            Some(cc) => {
                unsafe { *out = FfiVec3::from(cc.velocity) };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no CharacterController3D");
                StatusCode::ComponentNotFound
            }
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Set the skin width of the character controller.
#[no_mangle]
pub extern "C" fn acacia_character_controller3d_set_skin_width(
    entity: FfiEntity,
    value: f32,
) -> StatusCode {
    if script_commands::is_deferred() {
        return match with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            if world.get_component::<CharacterController3D>(e).is_none() {
                set_last_error("entity has no CharacterController3D");
                return StatusCode::ComponentNotFound;
            }
            script_commands::push_world_command(move |world| {
                if let Some(cc) = world.get_component_mut::<CharacterController3D>(e) {
                    cc.skin_width = value;
                }
            });
            StatusCode::Ok
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        };
    }

    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component_mut::<CharacterController3D>(e) {
            Some(cc) => {
                cc.skin_width = value;
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no CharacterController3D");
                StatusCode::ComponentNotFound
            }
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Set the slope limit of the character controller (radians).
#[no_mangle]
pub extern "C" fn acacia_character_controller3d_set_slope_limit(
    entity: FfiEntity,
    value: f32,
) -> StatusCode {
    if script_commands::is_deferred() {
        return match with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            if world.get_component::<CharacterController3D>(e).is_none() {
                set_last_error("entity has no CharacterController3D");
                return StatusCode::ComponentNotFound;
            }
            script_commands::push_world_command(move |world| {
                if let Some(cc) = world.get_component_mut::<CharacterController3D>(e) {
                    cc.slope_limit = value;
                }
            });
            StatusCode::Ok
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        };
    }

    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component_mut::<CharacterController3D>(e) {
            Some(cc) => {
                cc.slope_limit = value;
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no CharacterController3D");
                StatusCode::ComponentNotFound
            }
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Set the step height of the character controller.
#[no_mangle]
pub extern "C" fn acacia_character_controller3d_set_step_height(
    entity: FfiEntity,
    value: f32,
) -> StatusCode {
    if script_commands::is_deferred() {
        return match with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            if world.get_component::<CharacterController3D>(e).is_none() {
                set_last_error("entity has no CharacterController3D");
                return StatusCode::ComponentNotFound;
            }
            script_commands::push_world_command(move |world| {
                if let Some(cc) = world.get_component_mut::<CharacterController3D>(e) {
                    cc.step_height = value;
                }
            });
            StatusCode::Ok
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        };
    }

    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component_mut::<CharacterController3D>(e) {
            Some(cc) => {
                cc.step_height = value;
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no CharacterController3D");
                StatusCode::ComponentNotFound
            }
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_ecs::world::World;
    use acacia_scripting_core::ffi::entity::acacia_entity_create;
    use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};

    fn setup_world() -> World {
        let mut world = World::new();
        world.register_component::<CharacterController3D>("CharacterController3D");
        world.insert_resource(CharacterMotionBuffer::new());
        world
    }

    #[test]
    fn character_move_queues_motion() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        world.add_component(e, CharacterController3D::default());

        let status = acacia_character_controller3d_move(entity, 1.0, 2.0, 3.0);
        assert_eq!(status, StatusCode::Ok);

        let buffer = world.get_resource::<CharacterMotionBuffer>().unwrap();
        assert_eq!(buffer.len(), 1);

        clear_world_ptr();
    }

    #[test]
    fn character_move_dead_entity_returns_entity_dead() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        acacia_scripting_core::ffi::entity::acacia_entity_destroy(entity);

        let status = acacia_character_controller3d_move(entity, 1.0, 0.0, 0.0);
        assert_eq!(status, StatusCode::EntityDead);

        clear_world_ptr();
    }

    #[test]
    fn character_move_no_world_returns_internal_error() {
        clear_world_ptr();
        let status = acacia_character_controller3d_move(FfiEntity(1), 1.0, 0.0, 0.0);
        assert_eq!(status, StatusCode::InternalError);
    }

    #[test]
    fn get_is_grounded_default_false() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        world.add_component(e, CharacterController3D::default());

        let mut out: u8 = 255;
        let status =
            unsafe { acacia_character_controller3d_get_is_grounded(entity, &mut out as *mut u8) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(out, 0);

        clear_world_ptr();
    }

    #[test]
    fn get_is_grounded_returns_1_when_grounded() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        let cc = CharacterController3D {
            is_grounded: true,
            ..CharacterController3D::default()
        };
        world.add_component(e, cc);

        let mut out: u8 = 0;
        let status =
            unsafe { acacia_character_controller3d_get_is_grounded(entity, &mut out as *mut u8) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(out, 1);

        clear_world_ptr();
    }

    #[test]
    fn get_is_grounded_null_ptr_returns_invalid_argument() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let status =
            unsafe { acacia_character_controller3d_get_is_grounded(entity, std::ptr::null_mut()) };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn get_is_grounded_no_component_returns_not_found() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let mut out: u8 = 0;
        let status =
            unsafe { acacia_character_controller3d_get_is_grounded(entity, &mut out as *mut u8) };
        assert_eq!(status, StatusCode::ComponentNotFound);

        clear_world_ptr();
    }

    #[test]
    fn get_ground_normal_round_trip() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        let cc = CharacterController3D {
            ground_normal: glam::Vec3::new(0.0, 1.0, 0.0),
            ..CharacterController3D::default()
        };
        world.add_component(e, cc);

        let mut out = FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let status = unsafe {
            acacia_character_controller3d_get_ground_normal(entity, &mut out as *mut FfiVec3)
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(out.y, 1.0);

        clear_world_ptr();
    }

    #[test]
    fn get_ground_normal_null_ptr_returns_invalid_argument() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let status = unsafe {
            acacia_character_controller3d_get_ground_normal(entity, std::ptr::null_mut())
        };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn get_velocity_round_trip() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        let cc = CharacterController3D {
            velocity: glam::Vec3::new(1.0, 2.0, 3.0),
            ..CharacterController3D::default()
        };
        world.add_component(e, cc);

        let mut out = FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let status =
            unsafe { acacia_character_controller3d_get_velocity(entity, &mut out as *mut FfiVec3) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(out.x, 1.0);
        assert_eq!(out.y, 2.0);
        assert_eq!(out.z, 3.0);

        clear_world_ptr();
    }

    #[test]
    fn get_velocity_null_ptr_returns_invalid_argument() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let status =
            unsafe { acacia_character_controller3d_get_velocity(entity, std::ptr::null_mut()) };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn set_skin_width() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        world.add_component(e, CharacterController3D::default());

        let status = acacia_character_controller3d_set_skin_width(entity, 0.05);
        assert_eq!(status, StatusCode::Ok);

        let cc = world.get_component::<CharacterController3D>(e).unwrap();
        assert!((cc.skin_width - 0.05).abs() < 1e-6);

        clear_world_ptr();
    }

    #[test]
    fn set_slope_limit() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        world.add_component(e, CharacterController3D::default());

        let status = acacia_character_controller3d_set_slope_limit(entity, 1.0);
        assert_eq!(status, StatusCode::Ok);

        let cc = world.get_component::<CharacterController3D>(e).unwrap();
        assert!((cc.slope_limit - 1.0).abs() < 1e-6);

        clear_world_ptr();
    }

    #[test]
    fn set_step_height() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        world.add_component(e, CharacterController3D::default());

        let status = acacia_character_controller3d_set_step_height(entity, 0.5);
        assert_eq!(status, StatusCode::Ok);

        let cc = world.get_component::<CharacterController3D>(e).unwrap();
        assert!((cc.step_height - 0.5).abs() < 1e-6);

        clear_world_ptr();
    }

    #[test]
    fn set_skin_width_no_component_returns_not_found() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let status = acacia_character_controller3d_set_skin_width(entity, 0.05);
        assert_eq!(status, StatusCode::ComponentNotFound);

        clear_world_ptr();
    }

    #[test]
    fn set_skin_width_dead_entity_returns_entity_dead() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        acacia_scripting_core::ffi::entity::acacia_entity_destroy(entity);

        let status = acacia_character_controller3d_set_skin_width(entity, 0.05);
        assert_eq!(status, StatusCode::EntityDead);

        clear_world_ptr();
    }

    #[test]
    fn set_skin_width_no_world_returns_internal_error() {
        clear_world_ptr();
        let status = acacia_character_controller3d_set_skin_width(FfiEntity(1), 0.05);
        assert_eq!(status, StatusCode::InternalError);
    }

    #[test]
    fn get_is_grounded_dead_entity_returns_entity_dead() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        acacia_scripting_core::ffi::entity::acacia_entity_destroy(entity);

        let mut out: u8 = 0;
        let status =
            unsafe { acacia_character_controller3d_get_is_grounded(entity, &mut out as *mut u8) };
        assert_eq!(status, StatusCode::EntityDead);

        clear_world_ptr();
    }

    #[test]
    fn get_is_grounded_no_world_returns_internal_error() {
        clear_world_ptr();
        let mut out: u8 = 0;
        let status = unsafe {
            acacia_character_controller3d_get_is_grounded(FfiEntity(1), &mut out as *mut u8)
        };
        assert_eq!(status, StatusCode::InternalError);
    }
}
