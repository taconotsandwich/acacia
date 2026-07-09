use super::*;

#[cfg(test)]
mod tests {
    use acacia_ecs::world::World;

    use super::*;
    use crate::ffi::entity::acacia_entity_create;
    use crate::ffi::hierarchy::acacia_entity_set_parent;
    use crate::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
    use crate::script_commands::{
        begin_script_overlay, enter_deferred, exit_deferred, take_commands,
    };

    fn setup() -> World {
        clear_world_ptr();
        exit_deferred();
        let _ = take_commands();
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
    fn deferred_set_active_same_value_does_not_enqueue_command() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        enter_deferred();
        begin_script_overlay();

        assert_eq!(
            acacia_entity_set_active(entity, FfiBool::TRUE),
            StatusCode::Ok
        );
        assert!(take_commands().is_empty());

        assert_eq!(
            acacia_entity_set_active(entity, FfiBool::FALSE),
            StatusCode::Ok
        );
        assert_eq!(take_commands().len(), 1);

        assert_eq!(
            acacia_entity_set_active(entity, FfiBool::FALSE),
            StatusCode::Ok
        );
        assert!(take_commands().is_empty());

        exit_deferred();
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
    fn active_batches_read_write_and_report_statuses() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let parent = acacia_entity_create();
        let child = acacia_entity_create();
        let other = acacia_entity_create();
        assert_eq!(acacia_entity_set_parent(child, parent), StatusCode::Ok);

        let entities = [parent, other];
        let active_values = [FfiBool::FALSE, FfiBool::TRUE];
        let mut statuses = [StatusCode::InternalError; 2];
        let status = unsafe {
            acacia_entity_set_active_batch(
                entities.as_ptr(),
                active_values.as_ptr(),
                statuses.as_mut_ptr(),
                entities.len(),
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(statuses, [StatusCode::Ok, StatusCode::Ok]);

        let read_entities = [parent, child, other];
        let mut active_out = [FfiBool::FALSE; 3];
        let status = unsafe {
            acacia_entity_get_active_batch(
                read_entities.as_ptr(),
                active_out.as_mut_ptr(),
                read_entities.len(),
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(active_out, [FfiBool::FALSE, FfiBool::TRUE, FfiBool::TRUE]);

        let mut hierarchy_out = [FfiBool::TRUE; 3];
        let status = unsafe {
            acacia_entity_get_active_in_hierarchy_batch(
                read_entities.as_ptr(),
                hierarchy_out.as_mut_ptr(),
                read_entities.len(),
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(
            hierarchy_out,
            [FfiBool::FALSE, FfiBool::FALSE, FfiBool::TRUE]
        );

        clear_world_ptr();
    }

    #[test]
    fn set_active_batch_reports_partial_failures() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let alive = acacia_entity_create();
        let dead = acacia_entity_create();
        crate::ffi::entity::acacia_entity_destroy(dead);

        let entities = [alive, dead];
        let active_values = [FfiBool::TRUE, FfiBool::TRUE];
        let mut statuses = [StatusCode::Ok; 2];
        let status = unsafe {
            acacia_entity_set_active_batch(
                entities.as_ptr(),
                active_values.as_ptr(),
                statuses.as_mut_ptr(),
                entities.len(),
            )
        };
        assert_eq!(status, StatusCode::EntityDead);
        assert_eq!(statuses, [StatusCode::Ok, StatusCode::EntityDead]);

        clear_world_ptr();
    }

    #[test]
    fn active_batch_null_pointers_return_invalid_argument() {
        let entity = FfiEntity(1);
        let entities = [entity];
        let active_values = [FfiBool::TRUE];
        let mut active_out = [FfiBool::FALSE];
        let mut statuses = [StatusCode::Ok];

        assert_eq!(
            unsafe {
                acacia_entity_get_active_batch(
                    std::ptr::null(),
                    active_out.as_mut_ptr(),
                    entities.len(),
                )
            },
            StatusCode::InvalidArgument
        );
        assert_eq!(
            unsafe {
                acacia_entity_get_active_batch(
                    entities.as_ptr(),
                    std::ptr::null_mut(),
                    entities.len(),
                )
            },
            StatusCode::InvalidArgument
        );
        assert_eq!(
            unsafe {
                acacia_entity_set_active_batch(
                    std::ptr::null(),
                    active_values.as_ptr(),
                    statuses.as_mut_ptr(),
                    entities.len(),
                )
            },
            StatusCode::InvalidArgument
        );
        assert_eq!(
            unsafe {
                acacia_entity_set_active_batch(
                    entities.as_ptr(),
                    std::ptr::null(),
                    statuses.as_mut_ptr(),
                    entities.len(),
                )
            },
            StatusCode::InvalidArgument
        );
        assert_eq!(
            unsafe {
                acacia_entity_get_active_in_hierarchy_batch(
                    std::ptr::null(),
                    active_out.as_mut_ptr(),
                    entities.len(),
                )
            },
            StatusCode::InvalidArgument
        );
        assert_eq!(
            unsafe {
                acacia_entity_get_active_in_hierarchy_batch(
                    entities.as_ptr(),
                    std::ptr::null_mut(),
                    entities.len(),
                )
            },
            StatusCode::InvalidArgument
        );

        assert_eq!(
            unsafe { acacia_entity_get_active_batch(std::ptr::null(), std::ptr::null_mut(), 0) },
            StatusCode::Ok
        );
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
