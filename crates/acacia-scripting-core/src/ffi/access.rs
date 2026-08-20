use std::collections::HashSet;

use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::{
    hierarchy::{Parent, SetParentError},
    Resource, World,
};

use crate::error_buffer::set_last_error;
use crate::ffi::world_ptr::{with_world, with_world_mut};
use crate::script_commands::{push_command, CoreCommand};
use crate::status::StatusCode;
use crate::types::FfiEntity;

pub fn ffi_entity(entity: Entity) -> FfiEntity {
    FfiEntity((entity.generation() as u64) << 32 | entity.index() as u64)
}

pub fn entity(ffi: FfiEntity) -> Entity {
    Entity::from(ffi)
}

pub fn read_world<T>(f: impl FnOnce(&World) -> T) -> Option<T> {
    with_world(f)
}

pub fn write_world<T>(f: impl FnOnce(&mut World) -> T) -> Option<T> {
    with_world_mut(f)
}

pub fn read_resource<R: Resource, T>(f: impl FnOnce(&R) -> T) -> Result<T, StatusCode> {
    with_world(|world| world.get_resource::<R>().map(|resource| f(&resource)))
        .flatten()
        .ok_or(StatusCode::InternalError)
}

pub fn read_resource_optional<R: Resource, T>(f: impl FnOnce(&R) -> T) -> Option<Option<T>> {
    with_world(|world| world.get_resource::<R>().map(|resource| f(&resource)))
}

pub fn read_resource_or_default<R: Resource + Default, T>(f: impl FnOnce(&R) -> T) -> Option<T> {
    with_world(|world| {
        if let Some(resource) = world.get_resource::<R>() {
            f(&resource)
        } else {
            f(&R::default())
        }
    })
}

pub fn write_resource<R: Resource, T>(f: impl FnOnce(&mut R) -> T) -> Result<T, StatusCode> {
    with_world_mut(|world| world.get_resource_mut::<R>().map(f))
        .flatten()
        .ok_or(StatusCode::InternalError)
}

pub fn write_resource_optional<R: Resource, T>(f: impl FnOnce(&mut R) -> T) -> Option<Option<T>> {
    with_world_mut(|world| world.get_resource_mut::<R>().map(f))
}

pub fn spawn_entity() -> Result<Entity, StatusCode> {
    with_world_mut(World::spawn).ok_or(StatusCode::InternalError)
}

pub fn is_alive(entity: Entity) -> Result<bool, StatusCode> {
    with_world(|world| world.is_alive(entity)).ok_or(StatusCode::InternalError)
}

pub fn despawn_entity(entity: Entity) -> Result<bool, StatusCode> {
    with_world_mut(|world| world.despawn(entity)).ok_or(StatusCode::InternalError)
}

pub fn read_component<C: 'static, T>(
    entity: Entity,
    f: impl FnOnce(&C) -> T,
) -> Result<T, StatusCode> {
    with_world(|world| {
        if !world.is_alive(entity) {
            return Err(StatusCode::EntityDead);
        }
        world
            .get_component::<C>(entity)
            .map(|component| f(&component))
            .ok_or(StatusCode::ComponentNotFound)
    })
    .unwrap_or(Err(StatusCode::InternalError))
}

pub fn write_component<C: 'static, T>(
    entity: Entity,
    f: impl FnOnce(&mut C) -> T,
) -> Result<T, StatusCode> {
    with_world_mut(|world| {
        if !world.is_alive(entity) {
            return Err(StatusCode::EntityDead);
        }
        world
            .get_component_mut::<C>(entity)
            .map(f)
            .ok_or(StatusCode::ComponentNotFound)
    })
    .unwrap_or(Err(StatusCode::InternalError))
}

pub fn read_component_or_report<C: 'static, T>(
    entity: Entity,
    missing: &str,
    f: impl FnOnce(&C) -> T,
) -> Result<T, StatusCode> {
    let result = read_component(entity, f);
    match &result {
        Err(StatusCode::EntityDead) => set_last_error("entity is not alive"),
        Err(StatusCode::ComponentNotFound) => set_last_error(missing),
        Err(StatusCode::InternalError) => set_last_error("no world pointer set"),
        _ => {}
    }
    result
}

pub fn write_component_or_report<C: 'static, T>(
    entity: Entity,
    missing: &str,
    f: impl FnOnce(&mut C) -> T,
) -> Result<T, StatusCode> {
    let result = write_component(entity, f);
    match &result {
        Err(StatusCode::EntityDead) => set_last_error("entity is not alive"),
        Err(StatusCode::ComponentNotFound) => set_last_error(missing),
        Err(StatusCode::InternalError) => set_last_error("no world pointer set"),
        _ => {}
    }
    result
}

pub fn insert_component<C: Send + Sync + 'static>(entity: Entity, component: C) -> StatusCode {
    with_world_mut(|world| {
        if !world.is_alive(entity) {
            return StatusCode::EntityDead;
        }
        world.add_component(entity, component);
        StatusCode::Ok
    })
    .unwrap_or(StatusCode::InternalError)
}

/// Read bytes for a dynamically identified component into a caller buffer.
///
/// # Safety
///
/// `out_buf` must point to at least `buf_len` writable bytes.
pub unsafe fn read_dynamic_component(
    entity: Entity,
    component_id: ComponentTypeId,
    out_buf: *mut u8,
    buf_len: usize,
) -> StatusCode {
    with_world(|world| {
        if !world.is_alive(entity) {
            return StatusCode::EntityDead;
        }
        let Some(info) = world.component_registry().get(component_id) else {
            return StatusCode::ComponentNotFound;
        };
        if buf_len < info.layout.size() {
            return StatusCode::InvalidArgument;
        }
        let Some(bytes) = world.get_component_bytes_by_id(entity, component_id) else {
            return StatusCode::ComponentNotFound;
        };
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf, bytes.len()) };
        StatusCode::Ok
    })
    .unwrap_or(StatusCode::InternalError)
}

/// Insert dynamically identified component bytes onto an entity.
///
/// # Safety
///
/// `data` must point to a complete valid value matching the registered
/// component layout. A value with drop glue must have had its ownership
/// relinquished, and it must not alias another owned value. The caller may
/// reclaim ownership after an error, but not after success or unwind.
pub unsafe fn insert_dynamic_component(
    entity: Entity,
    component_id: ComponentTypeId,
    data: *const u8,
    data_len: usize,
) -> StatusCode {
    if data_len > 0 && data.is_null() {
        return StatusCode::InvalidArgument;
    }
    let bytes = if data_len == 0 {
        &[]
    } else {
        unsafe { std::slice::from_raw_parts(data, data_len) }
    };
    with_world_mut(|world| {
        if !world.is_alive(entity) {
            return StatusCode::EntityDead;
        }
        match world.add_component_by_id(entity, component_id, bytes) {
            Ok(()) => StatusCode::Ok,
            Err("entity is dead") => StatusCode::EntityDead,
            Err("component type not registered") => StatusCode::ComponentNotFound,
            Err("data size mismatch" | "component is not byte accessible") => {
                StatusCode::InvalidArgument
            }
            Err(_) => StatusCode::InternalError,
        }
    })
    .unwrap_or(StatusCode::InternalError)
}

pub fn remove_dynamic_component(entity: Entity, component_id: ComponentTypeId) -> StatusCode {
    with_world_mut(|world| {
        if !world.is_alive(entity) {
            return StatusCode::EntityDead;
        }
        match world.remove_component_by_id(entity, component_id) {
            Ok(_) => StatusCode::Ok,
            Err("entity is dead") => StatusCode::EntityDead,
            Err(_) => StatusCode::InternalError,
        }
    })
    .unwrap_or(StatusCode::InternalError)
}

/// Add another dynamically identified component instance onto an entity.
///
/// # Safety
///
/// `data` must point to a complete valid value matching the registered
/// component layout. A value with drop glue must have had its ownership
/// relinquished, and it must not alias another owned value. The caller may
/// reclaim ownership after an error, but not after success or unwind.
pub unsafe fn add_dynamic_instance(
    entity: Entity,
    component_id: ComponentTypeId,
    data: *const u8,
    data_len: usize,
) -> Result<usize, StatusCode> {
    if data_len > 0 && data.is_null() {
        return Err(StatusCode::InvalidArgument);
    }
    let bytes = if data_len == 0 {
        &[]
    } else {
        unsafe { std::slice::from_raw_parts(data, data_len) }
    };
    with_world_mut(|world| {
        if !world.is_alive(entity) {
            return Err(StatusCode::EntityDead);
        }
        match world.add_instance_by_id(entity, component_id, bytes) {
            Ok(index) => Ok(index),
            Err("entity is dead") => Err(StatusCode::EntityDead),
            Err("component type not registered") => Err(StatusCode::ComponentNotFound),
            Err("data size mismatch" | "component is not byte accessible") => {
                Err(StatusCode::InvalidArgument)
            }
            Err(_) => Err(StatusCode::InternalError),
        }
    })
    .unwrap_or(Err(StatusCode::InternalError))
}

pub fn dynamic_instance_count(
    entity: Entity,
    component_id: ComponentTypeId,
) -> Result<usize, StatusCode> {
    with_world(|world| Ok(world.get_instance_count_by_id(entity, component_id)))
        .unwrap_or(Err(StatusCode::InternalError))
}

/// Read bytes for a dynamically identified component instance into a caller buffer.
///
/// # Safety
///
/// `out_buf` must point to at least `buf_len` writable bytes.
pub unsafe fn read_dynamic_instance(
    entity: Entity,
    component_id: ComponentTypeId,
    instance_index: usize,
    out_buf: *mut u8,
    buf_len: usize,
) -> StatusCode {
    with_world(|world| {
        if !world.is_alive(entity) {
            return StatusCode::EntityDead;
        }
        match world.get_instance_by_id(entity, component_id, instance_index) {
            Ok(view) if buf_len < view.len() => StatusCode::InvalidArgument,
            Ok(view) => {
                unsafe { std::ptr::copy_nonoverlapping(view.as_ptr(), out_buf, view.len()) };
                StatusCode::Ok
            }
            Err(msg) if msg.contains("not found") || msg.contains("not registered") => {
                StatusCode::ComponentNotFound
            }
            Err(msg) if msg.contains("out of range") => StatusCode::InvalidArgument,
            Err(_) => StatusCode::InternalError,
        }
    })
    .unwrap_or(StatusCode::InternalError)
}

pub fn remove_dynamic_instance(
    entity: Entity,
    component_id: ComponentTypeId,
    extra_index: usize,
) -> StatusCode {
    with_world_mut(|world| {
        if !world.is_alive(entity) {
            return StatusCode::EntityDead;
        }
        if world.remove_instance_by_id(entity, component_id, extra_index) {
            StatusCode::Ok
        } else {
            StatusCode::ComponentNotFound
        }
    })
    .unwrap_or(StatusCode::InternalError)
}

pub fn set_parent(child: Entity, parent: Entity) -> StatusCode {
    with_world_mut(|world| {
        let status = parent_assignment_status(world, child, parent, false);
        if status != StatusCode::Ok {
            return status;
        }
        world.set_parent(child, parent);
        StatusCode::Ok
    })
    .unwrap_or(StatusCode::InternalError)
}

pub fn validate_parent_assignment(
    child: Entity,
    parent: Entity,
    include_pending: bool,
) -> StatusCode {
    with_world(|world| parent_assignment_status(world, child, parent, include_pending))
        .unwrap_or(StatusCode::InternalError)
}

fn parent_assignment_status(
    world: &World,
    child: Entity,
    parent: Entity,
    include_pending: bool,
) -> StatusCode {
    let validation = if include_pending {
        validate_pending_parent_assignment(world, child, parent)
    } else {
        world.validate_parent_assignment(child, parent)
    };
    match validation {
        Err(SetParentError::ChildNotAlive | SetParentError::ParentNotAlive) => {
            return StatusCode::EntityDead;
        }
        Err(SetParentError::SelfParent | SetParentError::Cycle) => {
            return StatusCode::InvalidArgument;
        }
        Ok(()) => {}
    }
    if !crate::node_guard::edge_allowed(world, child, parent) {
        return StatusCode::DimensionMismatch;
    }
    StatusCode::Ok
}

fn validate_pending_parent_assignment(
    world: &World,
    child: Entity,
    parent: Entity,
) -> Result<(), SetParentError> {
    if !world.is_alive(child) {
        return Err(SetParentError::ChildNotAlive);
    }
    if !world.is_alive(parent) {
        return Err(SetParentError::ParentNotAlive);
    }
    if child == parent {
        return Err(SetParentError::SelfParent);
    }

    let mut ancestor = parent;
    let mut visited = HashSet::new();
    loop {
        if ancestor == child || !visited.insert(ancestor) {
            return Err(SetParentError::Cycle);
        }
        let next = crate::script_commands::overlay_get_parent(ancestor)
            .unwrap_or_else(|| world.get_component::<Parent>(ancestor).map(|value| value.0));
        let Some(next) = next else {
            return Ok(());
        };
        ancestor = next;
    }
}

pub fn remove_parent(child: Entity) -> StatusCode {
    with_world_mut(|world| {
        if !world.is_alive(child) {
            return StatusCode::EntityDead;
        }
        world.remove_parent(child);
        StatusCode::Ok
    })
    .unwrap_or(StatusCode::InternalError)
}

pub fn set_active(entity: Entity, active: bool) -> StatusCode {
    with_world_mut(|world| {
        if !world.is_alive(entity) {
            return StatusCode::EntityDead;
        }
        world.set_active(entity, active);
        StatusCode::Ok
    })
    .unwrap_or(StatusCode::InternalError)
}

pub fn enqueue(command: CoreCommand) {
    push_command(command);
}

/// Guard a transform-insert FFI setter against the entity's dimension marker.
///
/// Returns `Some(status)` when the caller must bail with that status:
/// - `DimensionMismatch` if the marker forbids a transform of `transform_dim`
///   on this entity (a general node, or a node of the other dimension);
/// - `InternalError` if no world pointer is set.
///
/// Returns `None` when the write is permitted (no marker, or a matching
/// dimensional marker) and the caller should proceed with its insert/enqueue.
/// `transform_dim` is a [`crate::node_guard`] wire code.
pub fn guard_transform_insert(entity: Entity, transform_dim: u8) -> Option<StatusCode> {
    match with_world(|world| {
        crate::node_guard::transform_insert_allowed(world, entity, transform_dim)
    }) {
        Some(true) => None,
        Some(false) => {
            crate::error_buffer::set_last_error(
                "cannot add a transform to a node of a different dimension (general nodes have no transform)",
            );
            Some(StatusCode::DimensionMismatch)
        }
        None => {
            crate::error_buffer::set_last_error("no world pointer set");
            Some(StatusCode::InternalError)
        }
    }
}
