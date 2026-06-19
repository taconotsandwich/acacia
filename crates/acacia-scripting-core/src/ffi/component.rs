use crate::error_buffer::set_last_error;
use crate::ffi::{access, world_ptr::with_world};
use crate::script_commands::{is_deferred, CoreCommand};
use crate::status::StatusCode;
use crate::types::{FfiBool, FfiComponentTypeId, FfiEntity};

/// Return whether the entity has a component of the given type.
///
/// Returns `FfiBool::FALSE` if the entity is dead, the component is absent,
/// or no World pointer is set.
#[no_mangle]
pub extern "C" fn acacia_entity_has_component(
    entity: FfiEntity,
    type_id: FfiComponentTypeId,
) -> FfiBool {
    tracing::trace!(
        "acacia_entity_has_component called entity={:?} type_id={:?}",
        entity,
        type_id
    );
    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        let cid = acacia_core::ComponentTypeId::from(type_id);
        FfiBool::from(world.has_component_by_id(e, cid))
    }) {
        Some(b) => b,
        None => {
            set_last_error("no world pointer set");
            FfiBool::FALSE
        }
    }
}

/// Add or overwrite a component on an entity using raw byte data.
///
/// # Safety
///
/// `data` must point to `data_len` bytes of valid, properly-initialized
/// component data matching the layout registered for `type_id`.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_add_component(
    entity: FfiEntity,
    type_id: FfiComponentTypeId,
    data: *const u8,
    data_len: usize,
) -> StatusCode {
    tracing::trace!(
        "acacia_entity_add_component called entity={:?} type_id={:?} data_len={}",
        entity,
        type_id,
        data_len
    );
    if data.is_null() {
        set_last_error("data pointer is null");
        return StatusCode::InvalidArgument;
    }

    let e = acacia_core::Entity::from(entity);
    let cid = acacia_core::ComponentTypeId::from(type_id);
    if is_deferred() {
        match access::is_alive(e) {
            Ok(true) => {
                let bytes = unsafe { std::slice::from_raw_parts(data, data_len) }.to_vec();
                access::enqueue(CoreCommand::InsertComponentById {
                    entity: e,
                    component_id: cid,
                    data: bytes,
                });
                return StatusCode::Ok;
            }
            Ok(false) => {
                set_last_error("entity is dead");
                return StatusCode::EntityDead;
            }
            Err(_) => {
                set_last_error("no world pointer set");
                return StatusCode::InternalError;
            }
        }
    }

    match unsafe { access::insert_dynamic_component(e, cid, data, data_len) } {
        StatusCode::Ok => StatusCode::Ok,
        StatusCode::EntityDead => {
            set_last_error("entity is dead");
            StatusCode::EntityDead
        }
        StatusCode::ComponentNotFound => {
            set_last_error("component type not registered");
            StatusCode::ComponentNotFound
        }
        StatusCode::InvalidArgument => {
            set_last_error("data size mismatch");
            StatusCode::InvalidArgument
        }
        StatusCode::InternalError => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
        status => status,
    }
}

/// Read component data from an entity into the caller-supplied buffer.
///
/// Copies the component bytes identified by `type_id` from the entity into
/// `out_buf`. `buf_len` must be at least as large as the registered component
/// size.
///
/// Returns:
/// - `StatusCode::Ok`                on success
/// - `StatusCode::InvalidArgument`   if `out_buf` is null or `buf_len` is too small
/// - `StatusCode::EntityDead`        if the entity is not alive
/// - `StatusCode::ComponentNotFound` if the component is absent or type is unregistered
/// - `StatusCode::InternalError`     if no World is set
///
/// # Safety
///
/// `out_buf` must point to at least `buf_len` writable bytes.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_get_component(
    entity: FfiEntity,
    type_id: FfiComponentTypeId,
    out_buf: *mut u8,
    buf_len: u32,
) -> StatusCode {
    tracing::trace!(
        "acacia_entity_get_component called entity={:?} type_id={:?} buf_len={}",
        entity,
        type_id,
        buf_len
    );
    if out_buf.is_null() {
        set_last_error("out_buf is null");
        return StatusCode::InvalidArgument;
    }

    let e = acacia_core::Entity::from(entity);
    let cid = acacia_core::ComponentTypeId::from(type_id);
    match unsafe { access::read_dynamic_component(e, cid, out_buf, buf_len as usize) } {
        StatusCode::Ok => StatusCode::Ok,
        StatusCode::EntityDead => {
            set_last_error("entity is not alive");
            StatusCode::EntityDead
        }
        StatusCode::ComponentNotFound => {
            set_last_error("component type not registered");
            StatusCode::ComponentNotFound
        }
        StatusCode::InvalidArgument => {
            set_last_error("buf_len is smaller than component size");
            StatusCode::InvalidArgument
        }
        StatusCode::InternalError => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
        status => status,
    }
}

/// Remove a component from an entity by dynamic component type id.
///
/// Returns `StatusCode::Ok` if the component was removed or was not present,
/// `StatusCode::EntityDead` if the entity is not alive, or
/// `StatusCode::InternalError` if no World is set.
#[no_mangle]
pub extern "C" fn acacia_entity_remove_component(
    entity: FfiEntity,
    type_id: FfiComponentTypeId,
) -> StatusCode {
    tracing::trace!(
        "acacia_entity_remove_component called entity={:?} type_id={:?}",
        entity,
        type_id
    );
    let e = acacia_core::Entity::from(entity);
    let cid = acacia_core::ComponentTypeId::from(type_id);
    if is_deferred() {
        match access::is_alive(e) {
            Ok(true) => {
                access::enqueue(CoreCommand::RemoveComponentById {
                    entity: e,
                    component_id: cid,
                });
                return StatusCode::Ok;
            }
            Ok(false) => {
                set_last_error("entity is dead");
                return StatusCode::EntityDead;
            }
            Err(_) => {
                set_last_error("no world pointer set");
                return StatusCode::InternalError;
            }
        }
    }
    match access::remove_dynamic_component(e, cid) {
        StatusCode::EntityDead => {
            set_last_error("entity is dead");
            StatusCode::EntityDead
        }
        StatusCode::InternalError => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
        status => status,
    }
}

// ---------------------------------------------------------------------------
// Multi-instance FFI
// ---------------------------------------------------------------------------

/// Add another instance of a component to an entity. If the entity has no
/// base component yet, this behaves like `add_component`. The instance index
/// is written to `out_index` on success.
///
/// # Safety
///
/// `data` must point to `data_len` bytes of valid component data.
/// `out_index` must be a valid, writable pointer.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_add_instance(
    entity: FfiEntity,
    type_id: FfiComponentTypeId,
    data: *const u8,
    data_len: usize,
    out_index: *mut i32,
) -> StatusCode {
    if data.is_null() || out_index.is_null() {
        set_last_error("null pointer argument");
        return StatusCode::InvalidArgument;
    }

    let e = acacia_core::Entity::from(entity);
    let cid = acacia_core::ComponentTypeId::from(type_id);
    if is_deferred() {
        match access::is_alive(e) {
            Ok(true) => {
                let bytes = unsafe { std::slice::from_raw_parts(data, data_len) }.to_vec();
                access::enqueue(CoreCommand::AddInstanceById {
                    entity: e,
                    component_id: cid,
                    data: bytes,
                });
                unsafe { *out_index = -1 };
                return StatusCode::Ok;
            }
            Ok(false) => {
                set_last_error("entity is dead");
                return StatusCode::EntityDead;
            }
            Err(_) => {
                set_last_error("no world pointer set");
                return StatusCode::InternalError;
            }
        }
    }

    match unsafe { access::add_dynamic_instance(e, cid, data, data_len) } {
        Ok(idx) => {
            unsafe { *out_index = idx as i32 };
            StatusCode::Ok
        }
        Err(StatusCode::EntityDead) => {
            set_last_error("entity is dead");
            StatusCode::EntityDead
        }
        Err(StatusCode::ComponentNotFound) => {
            set_last_error("component type not registered");
            StatusCode::ComponentNotFound
        }
        Err(StatusCode::InvalidArgument) => {
            set_last_error("data size mismatch");
            StatusCode::InvalidArgument
        }
        Err(StatusCode::InternalError) => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
        Err(status) => status,
    }
}

/// Get the total number of instances of a component on an entity (base + extras).
/// Returns 0 if the entity is dead, the component is absent, or no World is set.
#[no_mangle]
pub extern "C" fn acacia_entity_get_instance_count(
    entity: FfiEntity,
    type_id: FfiComponentTypeId,
) -> i32 {
    let e = acacia_core::Entity::from(entity);
    let cid = acacia_core::ComponentTypeId::from(type_id);
    access::dynamic_instance_count(e, cid)
        .map(|count| count as i32)
        .unwrap_or(0)
}

/// Read a specific instance of a component into the caller-provided buffer.
/// Instance index 0 is the base component; index > 0 are extras.
///
/// # Safety
///
/// `out_buf` must point to at least `buf_len` writable bytes.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_get_instance(
    entity: FfiEntity,
    type_id: FfiComponentTypeId,
    instance_index: i32,
    out_buf: *mut u8,
    buf_len: u32,
) -> StatusCode {
    if out_buf.is_null() {
        set_last_error("out_buf is null");
        return StatusCode::InvalidArgument;
    }
    if instance_index < 0 {
        set_last_error("negative instance index");
        return StatusCode::InvalidArgument;
    }

    let e = acacia_core::Entity::from(entity);
    let cid = acacia_core::ComponentTypeId::from(type_id);
    match unsafe {
        access::read_dynamic_instance(e, cid, instance_index as usize, out_buf, buf_len as usize)
    } {
        StatusCode::Ok => StatusCode::Ok,
        StatusCode::EntityDead => {
            set_last_error("entity is not alive");
            StatusCode::EntityDead
        }
        StatusCode::ComponentNotFound => {
            set_last_error("instance or component not found");
            StatusCode::ComponentNotFound
        }
        StatusCode::InvalidArgument => {
            set_last_error("buffer too small or instance index out of range");
            StatusCode::InvalidArgument
        }
        StatusCode::InternalError => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
        status => status,
    }
}

/// Remove an extra instance of a component by its extra-index (0-based among
/// extras, i.e. the 2nd overall instance is extra_index 0).
#[no_mangle]
pub extern "C" fn acacia_entity_remove_instance(
    entity: FfiEntity,
    type_id: FfiComponentTypeId,
    extra_index: i32,
) -> StatusCode {
    if extra_index < 0 {
        set_last_error("negative extra index");
        return StatusCode::InvalidArgument;
    }

    let e = acacia_core::Entity::from(entity);
    let cid = acacia_core::ComponentTypeId::from(type_id);
    if is_deferred() {
        match access::is_alive(e) {
            Ok(true) => {
                access::enqueue(CoreCommand::RemoveInstanceById {
                    entity: e,
                    component_id: cid,
                    extra_index: extra_index as usize,
                });
                return StatusCode::Ok;
            }
            Ok(false) => {
                set_last_error("entity is dead");
                return StatusCode::EntityDead;
            }
            Err(_) => {
                set_last_error("no world pointer set");
                return StatusCode::InternalError;
            }
        }
    }
    match access::remove_dynamic_instance(e, cid, extra_index as usize) {
        StatusCode::Ok => StatusCode::Ok,
        StatusCode::ComponentNotFound => {
            set_last_error("instance not found");
            StatusCode::ComponentNotFound
        }
        StatusCode::EntityDead => {
            set_last_error("entity is dead");
            StatusCode::EntityDead
        }
        StatusCode::InternalError => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
        status => status,
    }
}

#[cfg(test)]
mod tests {
    use acacia_ecs::{transform3d::LocalTransform3D, world::World};

    use super::*;
    use crate::ffi::entity::acacia_entity_create;
    use crate::ffi::transform3d::acacia_entity_set_transform_3d;
    use crate::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
    use crate::types::{FfiComponentTypeId, FfiQuat, FfiTransform3D, FfiVec3};

    fn setup_world() -> World {
        let mut world = World::new();
        world.register_component::<LocalTransform3D>("LocalTransform3D");
        world
    }

    fn local_transform_type_id() -> FfiComponentTypeId {
        FfiComponentTypeId(acacia_core::ComponentTypeId::of::<LocalTransform3D>().0)
    }

    fn identity_transform() -> FfiTransform3D {
        FfiTransform3D {
            position: FfiVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            rotation: FfiQuat {
                x: 0.0,
                y: 0.0,
                z: 0.0,
                w: 1.0,
            },
            scale: FfiVec3 {
                x: 1.0,
                y: 1.0,
                z: 1.0,
            },
        }
    }

    #[test]
    fn has_component_false_without_component() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let result = acacia_entity_has_component(entity, local_transform_type_id());
        assert_eq!(result, FfiBool::FALSE);

        clear_world_ptr();
    }

    #[test]
    fn has_component_true_after_adding() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let t = identity_transform();
        unsafe { acacia_entity_set_transform_3d(entity, &t as *const FfiTransform3D) };

        let result = acacia_entity_has_component(entity, local_transform_type_id());
        assert_eq!(result, FfiBool::TRUE);

        clear_world_ptr();
    }

    #[test]
    fn has_component_false_for_dead_entity() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let t = identity_transform();
        unsafe { acacia_entity_set_transform_3d(entity, &t as *const FfiTransform3D) };
        crate::ffi::entity::acacia_entity_destroy(entity);

        let result = acacia_entity_has_component(entity, local_transform_type_id());
        assert_eq!(result, FfiBool::FALSE);

        clear_world_ptr();
    }

    #[test]
    fn has_component_no_world_returns_false() {
        clear_world_ptr();
        let result = acacia_entity_has_component(FfiEntity(1), local_transform_type_id());
        assert_eq!(result, FfiBool::FALSE);
    }

    #[test]
    fn add_component_success() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let t = identity_transform();
        let lt: LocalTransform3D = t.into();
        let status = unsafe {
            acacia_entity_add_component(
                entity,
                local_transform_type_id(),
                &lt as *const LocalTransform3D as *const u8,
                std::mem::size_of::<LocalTransform3D>(),
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(
            acacia_entity_has_component(entity, local_transform_type_id()),
            FfiBool::TRUE
        );

        clear_world_ptr();
    }

    #[test]
    fn add_component_overwrite() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let t = identity_transform();
        let lt: LocalTransform3D = t.into();
        unsafe {
            acacia_entity_add_component(
                entity,
                local_transform_type_id(),
                &lt as *const LocalTransform3D as *const u8,
                std::mem::size_of::<LocalTransform3D>(),
            )
        };
        let status = unsafe {
            acacia_entity_add_component(
                entity,
                local_transform_type_id(),
                &lt as *const LocalTransform3D as *const u8,
                std::mem::size_of::<LocalTransform3D>(),
            )
        };
        assert_eq!(status, StatusCode::Ok);

        clear_world_ptr();
    }

    #[test]
    fn add_component_null_data_returns_invalid_argument() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let status = unsafe {
            acacia_entity_add_component(
                entity,
                local_transform_type_id(),
                std::ptr::null(),
                std::mem::size_of::<LocalTransform3D>(),
            )
        };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn add_component_dead_entity_returns_entity_dead() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        crate::ffi::entity::acacia_entity_destroy(entity);
        let lt = LocalTransform3D::default();
        let status = unsafe {
            acacia_entity_add_component(
                entity,
                local_transform_type_id(),
                &lt as *const LocalTransform3D as *const u8,
                std::mem::size_of::<LocalTransform3D>(),
            )
        };
        assert_eq!(status, StatusCode::EntityDead);

        clear_world_ptr();
    }

    #[test]
    fn add_component_unregistered_type_returns_component_not_found() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let unknown_type_id = FfiComponentTypeId(0xDEAD_BEEF);
        let buf = [0u8; 4];
        let status = unsafe {
            acacia_entity_add_component(entity, unknown_type_id, buf.as_ptr(), buf.len())
        };
        assert_eq!(status, StatusCode::ComponentNotFound);

        clear_world_ptr();
    }

    #[test]
    fn add_component_wrong_size_returns_invalid_argument() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let buf = [0u8; 1];
        let status = unsafe {
            acacia_entity_add_component(entity, local_transform_type_id(), buf.as_ptr(), buf.len())
        };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn add_component_no_world_returns_internal_error() {
        clear_world_ptr();
        let buf = [0u8; std::mem::size_of::<LocalTransform3D>()];
        let status = unsafe {
            acacia_entity_add_component(
                FfiEntity(1),
                local_transform_type_id(),
                buf.as_ptr(),
                buf.len(),
            )
        };
        assert_eq!(status, StatusCode::InternalError);
    }

    #[test]
    fn remove_component_success() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let t = identity_transform();
        unsafe { acacia_entity_set_transform_3d(entity, &t as *const FfiTransform3D) };
        let status = acacia_entity_remove_component(entity, local_transform_type_id());
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(
            acacia_entity_has_component(entity, local_transform_type_id()),
            FfiBool::FALSE
        );

        clear_world_ptr();
    }

    #[test]
    fn remove_component_not_present_returns_ok() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let status = acacia_entity_remove_component(entity, local_transform_type_id());
        assert_eq!(status, StatusCode::Ok);

        clear_world_ptr();
    }

    #[test]
    fn remove_component_dead_entity_returns_entity_dead() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        crate::ffi::entity::acacia_entity_destroy(entity);
        let status = acacia_entity_remove_component(entity, local_transform_type_id());
        assert_eq!(status, StatusCode::EntityDead);

        clear_world_ptr();
    }

    #[test]
    fn remove_component_no_world_returns_internal_error() {
        clear_world_ptr();
        let status = acacia_entity_remove_component(FfiEntity(1), local_transform_type_id());
        assert_eq!(status, StatusCode::InternalError);
    }
}
