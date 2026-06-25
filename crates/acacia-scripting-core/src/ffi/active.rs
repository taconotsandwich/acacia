use crate::error_buffer::set_last_error;
use crate::ffi::{access, world_ptr::with_world};
use crate::script_commands::{is_deferred, CoreCommand};
use crate::status::StatusCode;
use crate::types::{FfiBool, FfiEntity};

fn get_active_from_world(world: &acacia_ecs::World, entity: FfiEntity) -> FfiBool {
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
}

fn get_active_in_hierarchy_from_world(world: &acacia_ecs::World, entity: FfiEntity) -> FfiBool {
    let e = acacia_core::Entity::from(entity);
    if !world.is_alive(e) {
        return FfiBool::FALSE;
    }
    let disabled = world.get::<acacia_ecs::disable::Disabled>(e).is_some();
    let disabled_by_parent = world
        .get::<acacia_ecs::disable::DisabledByParent>(e)
        .is_some();
    FfiBool::from(!disabled && !disabled_by_parent)
}

/// Return whether the entity's own active state is true (i.e. it does NOT have
/// the `Disabled` marker component). Returns `FfiBool::FALSE` if the entity is
/// dead or no World is set.
#[no_mangle]
pub extern "C" fn acacia_entity_get_active(entity: FfiEntity) -> FfiBool {
    with_world(|world| get_active_from_world(world, entity)).unwrap_or(FfiBool::FALSE)
}

/// Batch variant of [`acacia_entity_get_active`].
///
/// # Safety
///
/// If `count` is greater than zero, `entities` must point to `count` readable
/// `FfiEntity` values and `out_values` must point to `count` writable
/// `FfiBool` values.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_get_active_batch(
    entities: *const FfiEntity,
    out_values: *mut FfiBool,
    count: usize,
) -> StatusCode {
    if count == 0 {
        return StatusCode::Ok;
    }
    if entities.is_null() {
        set_last_error("null entities pointer");
        return StatusCode::InvalidArgument;
    }
    if out_values.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    let entities = unsafe { std::slice::from_raw_parts(entities, count) };
    let out_values = unsafe { std::slice::from_raw_parts_mut(out_values, count) };

    match with_world(|world| {
        for (&entity, out_value) in entities.iter().zip(out_values.iter_mut()) {
            *out_value = get_active_from_world(world, entity);
        }
    }) {
        Some(()) => StatusCode::Ok,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Set the entity's active state. Uses `World::set_active` which handles
/// `Disabled`/`DisabledByParent` propagation to descendants.
#[no_mangle]
pub extern "C" fn acacia_entity_set_active(entity: FfiEntity, active: FfiBool) -> StatusCode {
    let e = acacia_core::Entity::from(entity);
    let active = bool::from(active);
    if is_deferred() {
        match with_world(|world| {
            if !world.is_alive(e) {
                return StatusCode::EntityDead;
            }
            let current = crate::script_commands::overlay_get_active(e)
                .unwrap_or_else(|| world.get::<acacia_ecs::disable::Disabled>(e).is_none());
            if current == active {
                return StatusCode::Ok;
            }
            crate::script_commands::overlay_record_active(e, active);
            access::enqueue(CoreCommand::SetActive { entity: e, active });
            StatusCode::Ok
        }) {
            Some(StatusCode::Ok) => return StatusCode::Ok,
            Some(StatusCode::EntityDead) => {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            Some(status) => return status,
            None => {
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

/// Batch variant of [`acacia_entity_set_active`].
///
/// Each item follows scalar active-set semantics. When `statuses` is non-null,
/// it receives one status per item. The return value is `Ok` only when every
/// item succeeds; otherwise it is the first failing item status.
///
/// # Safety
///
/// If `count` is greater than zero, `entities` must point to `count` readable
/// `FfiEntity` values and `active_values` must point to `count` readable
/// `FfiBool` values. `statuses`, when non-null, must point to `count` writable
/// `StatusCode` values.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_set_active_batch(
    entities: *const FfiEntity,
    active_values: *const FfiBool,
    statuses: *mut StatusCode,
    count: usize,
) -> StatusCode {
    if count == 0 {
        return StatusCode::Ok;
    }
    if entities.is_null() {
        set_last_error("null entities pointer");
        return StatusCode::InvalidArgument;
    }
    if active_values.is_null() {
        set_last_error("null active-values pointer");
        return StatusCode::InvalidArgument;
    }

    let entities = unsafe { std::slice::from_raw_parts(entities, count) };
    let active_values = unsafe { std::slice::from_raw_parts(active_values, count) };
    let mut first_failure = StatusCode::Ok;

    for (index, (&entity, &active)) in entities.iter().zip(active_values.iter()).enumerate() {
        let status = acacia_entity_set_active(entity, active);
        if !statuses.is_null() {
            unsafe {
                *statuses.add(index) = status;
            }
        }
        if first_failure == StatusCode::Ok && status != StatusCode::Ok {
            first_failure = status;
        }
    }

    first_failure
}

/// Return whether the entity is active in the full hierarchy: it must not be
/// `Disabled` itself AND must not be `DisabledByParent`.
///
/// Returns `FfiBool::FALSE` if the entity is dead or no World is set.
#[no_mangle]
pub extern "C" fn acacia_entity_get_active_in_hierarchy(entity: FfiEntity) -> FfiBool {
    with_world(|world| get_active_in_hierarchy_from_world(world, entity)).unwrap_or(FfiBool::FALSE)
}

/// Batch variant of [`acacia_entity_get_active_in_hierarchy`].
///
/// # Safety
///
/// If `count` is greater than zero, `entities` must point to `count` readable
/// `FfiEntity` values and `out_values` must point to `count` writable
/// `FfiBool` values.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_get_active_in_hierarchy_batch(
    entities: *const FfiEntity,
    out_values: *mut FfiBool,
    count: usize,
) -> StatusCode {
    if count == 0 {
        return StatusCode::Ok;
    }
    if entities.is_null() {
        set_last_error("null entities pointer");
        return StatusCode::InvalidArgument;
    }
    if out_values.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    let entities = unsafe { std::slice::from_raw_parts(entities, count) };
    let out_values = unsafe { std::slice::from_raw_parts_mut(out_values, count) };

    match with_world(|world| {
        for (&entity, out_value) in entities.iter().zip(out_values.iter_mut()) {
            *out_value = get_active_in_hierarchy_from_world(world, entity);
        }
    }) {
        Some(()) => StatusCode::Ok,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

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
