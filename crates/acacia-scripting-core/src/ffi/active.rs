use crate::error_buffer::set_last_error;
use crate::ffi::{access, world_ptr::with_world};
use crate::script_commands::{is_deferred, CoreCommand};
use crate::status::StatusCode;
use crate::types::{FfiBool, FfiEntity};

/// Return whether the entity's own active state is true (i.e. it does NOT have
/// the `Disabled` marker component). Returns `FfiBool::FALSE` if the entity is
/// dead or no World is set.
#[no_mangle]
pub extern "C" fn acacia_entity_get_active(entity: FfiEntity) -> FfiBool {
    with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            return FfiBool::FALSE;
        }
        if is_deferred() {
            if let Some(active) = crate::script_commands::overlay_get_active(e) {
                return FfiBool::from(active);
            }
        }
        let disabled = world.get::<acacia_ecs::disable::Disabled>(e).is_some();
        FfiBool::from(!disabled)
    })
    .unwrap_or(FfiBool::FALSE)
}

/// Set the entity's active state. Uses `World::set_active` which handles
/// `Disabled`/`DisabledByParent` propagation to descendants.
#[no_mangle]
pub extern "C" fn acacia_entity_set_active(entity: FfiEntity, active: FfiBool) -> StatusCode {
    let e = acacia_core::Entity::from(entity);
    let active = bool::from(active);
    if is_deferred() {
        match access::is_alive(e) {
            Ok(true) => {
                crate::script_commands::overlay_record_active(e, active);
                access::enqueue(CoreCommand::SetActive { entity: e, active });
                return StatusCode::Ok;
            }
            Ok(false) => {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            Err(_) => {
                set_last_error("no world pointer set");
                return StatusCode::InternalError;
            }
        }
    }
    match access::set_active(e, active) {
        StatusCode::Ok => StatusCode::Ok,
        StatusCode::EntityDead => {
            set_last_error("entity is not alive");
            StatusCode::EntityDead
        }
        StatusCode::InternalError => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
        status => status,
    }
}

/// Return whether the entity is active in the full hierarchy: it must not be
/// `Disabled` itself AND must not be `DisabledByParent`.
///
/// Returns `FfiBool::FALSE` if the entity is dead or no World is set.
#[no_mangle]
pub extern "C" fn acacia_entity_get_active_in_hierarchy(entity: FfiEntity) -> FfiBool {
    with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            return FfiBool::FALSE;
        }
        let disabled = world.get::<acacia_ecs::disable::Disabled>(e).is_some();
        let disabled_by_parent = world
            .get::<acacia_ecs::disable::DisabledByParent>(e)
            .is_some();
        FfiBool::from(!disabled && !disabled_by_parent)
    })
    .unwrap_or(FfiBool::FALSE)
}

#[cfg(test)]
mod tests {
    use acacia_ecs::world::World;

    use super::*;
    use crate::ffi::entity::acacia_entity_create;
    use crate::ffi::hierarchy::acacia_entity_set_parent;
    use crate::ffi::world_ptr::{clear_world_ptr, set_world_ptr};

    fn setup() -> World {
        clear_world_ptr();
        let mut world = World::new();
        world.register_component::<acacia_ecs::hierarchy::Parent>("Parent");
        world.register_component::<acacia_ecs::hierarchy::Children>("Children");
        world.register_component::<acacia_ecs::disable::Disabled>("Disabled");
        world.register_component::<acacia_ecs::disable::DisabledByParent>("DisabledByParent");
        world
    }

    #[test]
    fn new_entity_is_active() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        assert_eq!(acacia_entity_get_active(entity), FfiBool::TRUE);
        assert_eq!(acacia_entity_get_active_in_hierarchy(entity), FfiBool::TRUE);

        clear_world_ptr();
    }

    #[test]
    fn set_active_false_makes_inactive() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let status = acacia_entity_set_active(entity, FfiBool::FALSE);
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(acacia_entity_get_active(entity), FfiBool::FALSE);

        clear_world_ptr();
    }

    #[test]
    fn set_active_true_re_enables() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        acacia_entity_set_active(entity, FfiBool::FALSE);
        acacia_entity_set_active(entity, FfiBool::TRUE);
        assert_eq!(acacia_entity_get_active(entity), FfiBool::TRUE);

        clear_world_ptr();
    }

    #[test]
    fn disabled_parent_makes_child_inactive_in_hierarchy() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let parent = acacia_entity_create();
        let child = acacia_entity_create();
        acacia_entity_set_parent(child, parent);

        acacia_entity_set_active(parent, FfiBool::FALSE);

        assert_eq!(acacia_entity_get_active(child), FfiBool::TRUE);
        assert_eq!(acacia_entity_get_active_in_hierarchy(child), FfiBool::FALSE);

        clear_world_ptr();
    }

    #[test]
    fn re_enable_parent_re_enables_child_in_hierarchy() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let parent = acacia_entity_create();
        let child = acacia_entity_create();
        acacia_entity_set_parent(child, parent);

        acacia_entity_set_active(parent, FfiBool::FALSE);
        acacia_entity_set_active(parent, FfiBool::TRUE);

        assert_eq!(acacia_entity_get_active_in_hierarchy(child), FfiBool::TRUE);

        clear_world_ptr();
    }

    #[test]
    fn dead_entity_returns_false() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        crate::ffi::entity::acacia_entity_destroy(entity);

        assert_eq!(acacia_entity_get_active(entity), FfiBool::FALSE);
        assert_eq!(
            acacia_entity_get_active_in_hierarchy(entity),
            FfiBool::FALSE
        );

        clear_world_ptr();
    }

    #[test]
    fn set_active_dead_entity_returns_entity_dead() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        crate::ffi::entity::acacia_entity_destroy(entity);

        let status = acacia_entity_set_active(entity, FfiBool::TRUE);
        assert_eq!(status, StatusCode::EntityDead);

        clear_world_ptr();
    }

    #[test]
    fn get_active_no_world_returns_false() {
        clear_world_ptr();
        assert_eq!(acacia_entity_get_active(FfiEntity(1)), FfiBool::FALSE);
    }

    #[test]
    fn get_active_in_hierarchy_no_world_returns_false() {
        clear_world_ptr();
        assert_eq!(
            acacia_entity_get_active_in_hierarchy(FfiEntity(1)),
            FfiBool::FALSE
        );
    }

    #[test]
    fn set_active_no_world_returns_internal_error() {
        clear_world_ptr();
        let status = acacia_entity_set_active(FfiEntity(1), FfiBool::TRUE);
        assert_eq!(status, StatusCode::InternalError);
    }

    #[test]
    fn deferred_active_reads_pending_write() {
        use crate::script_commands::{
            begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred, take_commands,
        };

        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        assert_eq!(acacia_entity_get_active(entity), FfiBool::TRUE);

        enter_deferred();
        begin_script_overlay();

        let status = acacia_entity_set_active(entity, FfiBool::FALSE);
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(acacia_entity_get_active(entity), FfiBool::FALSE);

        let live_disabled = world
            .get::<acacia_ecs::disable::Disabled>(acacia_core::Entity::from(entity))
            .is_some();
        assert!(!live_disabled);

        end_script_overlay();
        exit_deferred();
        let _ = take_commands();
        clear_world_ptr();
    }
}
