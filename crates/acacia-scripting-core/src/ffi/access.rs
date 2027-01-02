use acacia_core::engine::EntityBits;
use std::collections::HashSet;
use std::mem::MaybeUninit;

use acacia_core::playback::{PlaybackHandle, PlaybackStatus};
use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::{
    Resource, World,
    hierarchy::{Parent, SetParentError},
};

use crate::error_buffer::{report, set_last_error};
use crate::ffi::world_ptr::{with_world, with_world_mut};
use crate::script_commands::{
    CoreCommand, is_deferred, overlay_get_value, overlay_record_value, push_command, push_world_command,
};
use crate::status::StatusCode;
use crate::types::{FfiEntity, FfiPlaybackHandle, FfiPlaybackStatus};
use acacia_ffi_abi::{ArgError, Out, copy_exact};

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

/// Run `f` on the bound world. With no world bound this sets "no world
/// pointer set" and fails with `InternalError`.
pub fn with_world_status<T>(f: impl FnOnce(&World) -> Result<T, StatusCode>) -> Result<T, StatusCode> {
    with_world(f).unwrap_or_else(|| {
        set_last_error("no world pointer set");
        Err(StatusCode::InternalError)
    })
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
    with_world(|world| match world.get_resource::<R>() {
        Some(resource) => f(&resource),
        _ => f(&R::default()),
    })
}

pub fn write_resource<R: Resource, T>(f: impl FnOnce(&mut R) -> T) -> Result<T, StatusCode> {
    with_world_mut(|world| world.get_resource_mut::<R>().map(|mut resource| f(&mut resource)))
        .flatten()
        .ok_or(StatusCode::InternalError)
}

pub fn write_resource_optional<R: Resource, T>(f: impl FnOnce(&mut R) -> T) -> Option<Option<T>> {
    with_world_mut(|world| world.get_resource_mut::<R>().map(|mut resource| f(&mut resource)))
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

pub fn read_component<C: 'static, T>(entity: Entity, f: impl FnOnce(&C) -> T) -> Result<T, StatusCode> {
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

pub fn write_component<C: 'static, T>(entity: Entity, f: impl FnOnce(&mut C) -> T) -> Result<T, StatusCode> {
    with_world_mut(|world| {
        if !world.is_alive(entity) {
            return Err(StatusCode::EntityDead);
        }
        world
            .get_component_mut::<C>(entity)
            .map(|mut component| f(&mut component))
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

/// Copy a dynamically identified component's bytes into the front of `out`.
///
/// `out` shorter than the registered component size is `InvalidArgument`.
pub fn read_dynamic_component(
    entity: Entity,
    component_id: ComponentTypeId,
    out: &mut [MaybeUninit<u8>],
) -> StatusCode {
    with_world(|world| {
        if !world.is_alive(entity) {
            return StatusCode::EntityDead;
        }
        let Some(info) = world.component_registry().get(component_id) else {
            return StatusCode::ComponentNotFound;
        };
        if out.len() < info.layout.size() {
            return StatusCode::InvalidArgument;
        }
        let Some(bytes) = world.get_component_bytes_by_id(entity, component_id) else {
            return StatusCode::ComponentNotFound;
        };
        if !copy_exact(out, &bytes).is_complete() {
            return StatusCode::InvalidArgument;
        }
        StatusCode::Ok
    })
    .unwrap_or(StatusCode::InternalError)
}

/// Insert dynamically identified component bytes onto an entity. On an error
/// the value in `bytes` stays the caller's; on success storage owns it.
pub fn insert_dynamic_component(entity: Entity, component_id: ComponentTypeId, bytes: &[u8]) -> StatusCode {
    with_world_mut(|world| {
        if !world.is_alive(entity) {
            return StatusCode::EntityDead;
        }
        match world.add_component_by_id(entity, component_id, bytes) {
            Ok(()) => StatusCode::Ok,
            Err(acacia_ecs::DynamicComponentError::EntityDead) => StatusCode::EntityDead,
            Err(acacia_ecs::DynamicComponentError::NotRegistered) => StatusCode::ComponentNotFound,
            Err(
                acacia_ecs::DynamicComponentError::SizeMismatch { .. }
                | acacia_ecs::DynamicComponentError::NotByteAccessible,
            ) => StatusCode::InvalidArgument,
            Err(
                acacia_ecs::DynamicComponentError::TypeMismatch
                | acacia_ecs::DynamicComponentError::EmptyBatch
                | acacia_ecs::DynamicComponentError::DuplicateComponent
                | acacia_ecs::DynamicComponentError::RemovalPrevented { .. },
            ) => StatusCode::InternalError,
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
            Err(acacia_ecs::DynamicComponentError::EntityDead) => StatusCode::EntityDead,
            Err(
                acacia_ecs::DynamicComponentError::NotRegistered
                | acacia_ecs::DynamicComponentError::TypeMismatch
                | acacia_ecs::DynamicComponentError::NotByteAccessible
                | acacia_ecs::DynamicComponentError::SizeMismatch { .. }
                | acacia_ecs::DynamicComponentError::EmptyBatch
                | acacia_ecs::DynamicComponentError::DuplicateComponent
                | acacia_ecs::DynamicComponentError::RemovalPrevented { .. },
            ) => StatusCode::InternalError,
        }
    })
    .unwrap_or(StatusCode::InternalError)
}

/// Add another dynamically identified component instance onto an entity. On
/// an error the value in `bytes` stays the caller's; on success storage owns it.
pub fn add_dynamic_instance(entity: Entity, component_id: ComponentTypeId, bytes: &[u8]) -> Result<usize, StatusCode> {
    with_world_mut(|world| {
        if !world.is_alive(entity) {
            return Err(StatusCode::EntityDead);
        }
        match world.add_instance_by_id(entity, component_id, bytes) {
            Ok(index) => Ok(index),
            Err(acacia_ecs::DynamicComponentError::EntityDead) => Err(StatusCode::EntityDead),
            Err(acacia_ecs::DynamicComponentError::NotRegistered) => Err(StatusCode::ComponentNotFound),
            Err(
                acacia_ecs::DynamicComponentError::SizeMismatch { .. }
                | acacia_ecs::DynamicComponentError::NotByteAccessible,
            ) => Err(StatusCode::InvalidArgument),
            Err(
                acacia_ecs::DynamicComponentError::TypeMismatch
                | acacia_ecs::DynamicComponentError::EmptyBatch
                | acacia_ecs::DynamicComponentError::DuplicateComponent
                | acacia_ecs::DynamicComponentError::RemovalPrevented { .. },
            ) => Err(StatusCode::InternalError),
        }
    })
    .unwrap_or(Err(StatusCode::InternalError))
}

pub fn dynamic_instance_count(entity: Entity, component_id: ComponentTypeId) -> Result<usize, StatusCode> {
    with_world(|world| Ok(world.get_instance_count_by_id(entity, component_id)))
        .unwrap_or(Err(StatusCode::InternalError))
}

/// Copy a dynamically identified component instance's bytes into the front
/// of `out`. `out` shorter than the instance is `InvalidArgument`.
pub fn read_dynamic_instance(
    entity: Entity,
    component_id: ComponentTypeId,
    instance_index: usize,
    out: &mut [MaybeUninit<u8>],
) -> StatusCode {
    with_world(|world| {
        if !world.is_alive(entity) {
            return StatusCode::EntityDead;
        }
        match world.get_instance_by_id(entity, component_id, instance_index) {
            Ok(view) if copy_exact(out, &view).is_complete() => StatusCode::Ok,
            Ok(_) | Err(acacia_ecs::InstanceLookupError::IndexOutOfRange) => StatusCode::InvalidArgument,
            Err(acacia_ecs::InstanceLookupError::EntityDead) => StatusCode::EntityDead,
            Err(acacia_ecs::InstanceLookupError::NotRegistered | acacia_ecs::InstanceLookupError::NotFound) => {
                StatusCode::ComponentNotFound
            }
            Err(acacia_ecs::InstanceLookupError::NotByteAccessible { .. }) => StatusCode::InternalError,
        }
    })
    .unwrap_or(StatusCode::InternalError)
}

pub fn remove_dynamic_instance(entity: Entity, component_id: ComponentTypeId, extra_index: usize) -> StatusCode {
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

pub fn validate_parent_assignment(child: Entity, parent: Entity, include_pending: bool) -> StatusCode {
    with_world(|world| parent_assignment_status(world, child, parent, include_pending))
        .unwrap_or(StatusCode::InternalError)
}

fn parent_assignment_status(world: &World, child: Entity, parent: Entity, include_pending: bool) -> StatusCode {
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
    if !acacia_script_fields::node_guard::edge_allowed(world, child, parent) {
        return StatusCode::DimensionMismatch;
    }
    StatusCode::Ok
}

fn validate_pending_parent_assignment(world: &World, child: Entity, parent: Entity) -> Result<(), SetParentError> {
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
/// `transform_dim` is a [`acacia_script_fields::node_guard`] wire code.
pub fn guard_transform_insert(entity: Entity, transform_dim: u8) -> Option<StatusCode> {
    match with_world(|world| acacia_script_fields::node_guard::transform_insert_allowed(world, entity, transform_dim)) {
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

/// Sets `"no world pointer set"` and returns `StatusCode::InternalError`.
pub fn no_world_status() -> StatusCode {
    set_last_error("no world pointer set");
    StatusCode::InternalError
}

/// Runs `f` on the bound mutable world. With no world bound this sets `"no
/// world pointer set"` and fails with [`StatusCode::InternalError`].
pub fn write_world_status<T>(f: impl FnOnce(&mut World) -> Result<T, StatusCode>) -> Result<T, StatusCode> {
    with_world_mut(f).unwrap_or_else(|| Err(no_world_status()))
}

/// Runs `f` on `entity` inside the bound read-only world after verifying the
/// entity is alive.
pub fn with_alive_entity<T>(
    entity: Entity,
    f: impl FnOnce(&World, Entity) -> Result<T, StatusCode>,
) -> Result<T, StatusCode> {
    with_world_status(|world| {
        if !world.is_alive(entity) {
            set_last_error("entity is not alive");
            return Err(StatusCode::EntityDead);
        }
        f(world, entity)
    })
}

/// Runs `f` on `entity` inside the bound mutable world after verifying the
/// entity is alive.
pub fn with_alive_entity_mut<T>(
    entity: Entity,
    f: impl FnOnce(&mut World, Entity) -> Result<T, StatusCode>,
) -> Result<T, StatusCode> {
    write_world_status(|world| {
        if !world.is_alive(entity) {
            set_last_error("entity is not alive");
            return Err(StatusCode::EntityDead);
        }
        f(world, entity)
    })
}

/// Runs `f` with the entity's component `C`, setting an error diagnostic if the
/// world is missing, the entity is dead, or `C` is absent.
pub fn with_component_or_report<C: 'static>(
    entity: FfiEntity,
    missing: &str,
    f: impl FnOnce(&World, Entity, &C) -> StatusCode,
) -> StatusCode {
    with_alive_entity(Entity::from(entity), |world, e| {
        let Some(component) = world.get_component::<C>(e) else {
            set_last_error(missing);
            return Err(StatusCode::ComponentNotFound);
        };
        Ok(f(world, e, &component))
    })
    .unwrap_or_else(|status| status)
}

/// Runs `f` with mutable access to the entity's component `C`, setting an
/// error diagnostic if the world is missing, the entity is dead, or `C` is absent.
pub fn with_component_mut_or_report<C: 'static>(
    entity: FfiEntity,
    missing: &str,
    f: impl FnOnce(&mut C) -> StatusCode,
) -> StatusCode {
    write_component_or_report::<C, StatusCode>(Entity::from(entity), missing, f).unwrap_or_else(|status| status)
}

/// Mutates component `C` on `entity` if the entity is alive and owns `C`. A
/// missing entity or missing component succeeds as a no-op; no bound world is
/// `InternalError`.
pub fn with_component_if_present<C: 'static>(entity: FfiEntity, f: impl FnOnce(&mut C)) -> StatusCode {
    let applied = with_world_mut(|world| {
        let entity = Entity::from(entity);
        if world.is_alive(entity)
            && let Some(mut component) = world.get_component_mut::<C>(entity)
        {
            f(&mut component);
        }
    });
    applied.map_or_else(no_world_status, |()| StatusCode::Ok)
}

/// Runs a fire-and-forget component mutation either immediately (when not
/// deferred) or by calling `enqueue` during deferred script dispatch.
pub fn dispatch_component_command<C: 'static>(
    entity: FfiEntity,
    enqueue: impl FnOnce(Entity),
    immediate: impl FnOnce(&mut C),
) -> StatusCode {
    if is_deferred() {
        enqueue(Entity::from(entity));
        return StatusCode::Ok;
    }
    with_component_if_present(entity, immediate)
}

/// Queries an owned playback status from component `C` on `entity`, mapping a
/// dead entity or missing component to `PlaybackStatus::TARGET_LOST` and an
/// invalid handle to `PlaybackStatus::UNKNOWN`.
pub fn query_owned_playback<C: 'static>(
    entity: FfiEntity,
    handle: FfiPlaybackHandle,
    out: Out<'_, FfiPlaybackStatus>,
    query: impl FnOnce(&C, PlaybackHandle) -> PlaybackStatus,
) -> StatusCode {
    if out.is_null() {
        return report("out", ArgError::Null { len: None });
    }
    let handle = acacia_core::__private::playback::handle_from_raw(handle.id);
    let Some(status) = with_world(|world| {
        let entity = Entity::from(entity);
        if !handle.is_valid() {
            PlaybackStatus::UNKNOWN
        } else if !world.is_alive(entity) {
            PlaybackStatus::TARGET_LOST
        } else {
            world
                .get_component::<C>(entity)
                .map_or(PlaybackStatus::TARGET_LOST, |component| query(&component, handle))
        }
    }) else {
        return no_world_status();
    };
    out.write(FfiPlaybackStatus {
        result: status.result as u8,
        contribution: status.contribution as u8,
    });
    StatusCode::Ok
}

/// Reads a script's pending overlay value under `key` when in deferred mode.
pub fn observed_overlay_value<T: Clone + 'static>(entity: Entity, key: &'static str) -> Option<T> {
    is_deferred().then(|| overlay_get_value(entity, key)).flatten()
}

/// Reads an overlaid value from `key` (during deferred dispatch) or falls back
/// to component `C`, writing the converted result to `out`.
pub fn read_overlaid_or_component<C: 'static, F, P: Clone + 'static>(
    entity: FfiEntity,
    key: &'static str,
    missing: &str,
    out: Out<'_, F>,
    from_overlay: impl FnOnce(P) -> F,
    from_component: impl FnOnce(&C) -> F,
) -> StatusCode {
    if out.is_null() {
        return report("out", ArgError::Null { len: None });
    }
    match with_alive_entity(Entity::from(entity), |world, e| {
        if let Some(pending) = observed_overlay_value::<P>(e, key) {
            return Ok(from_overlay(pending));
        }
        let Some(component) = world.get_component::<C>(e) else {
            set_last_error(missing);
            return Err(StatusCode::ComponentNotFound);
        };
        Ok(from_component(&component))
    }) {
        Ok(value) => {
            out.write(value);
            StatusCode::Ok
        }
        Err(status) => status,
    }
}

/// Reads a single setting/field of component `C`, preferring a deferred overlay
/// entry at `key` when present.
pub fn read_overlaid_field<C: 'static, T: Clone + 'static, F>(
    entity: FfiEntity,
    key: &'static str,
    missing: &str,
    out: Out<'_, F>,
    read: impl FnOnce(&C) -> T,
    encode: impl FnOnce(T) -> F,
) -> StatusCode {
    if out.is_null() {
        return report("out", ArgError::Null { len: None });
    }
    match with_alive_entity(Entity::from(entity), |world, e| {
        if let Some(pending) = observed_overlay_value::<T>(e, key) {
            return Ok(pending);
        }
        let Some(component) = world.get_component::<C>(e) else {
            set_last_error(missing);
            return Err(StatusCode::ComponentNotFound);
        };
        Ok(read(&component))
    }) {
        Ok(value) => {
            out.write(encode(value));
            StatusCode::Ok
        }
        Err(status) => status,
    }
}

/// Reads component `C` merged with any partial deferred overlay `P` under `key`.
pub fn read_overlaid_merged<C: 'static, F, P: Clone + 'static>(
    entity: FfiEntity,
    key: &'static str,
    missing: &str,
    out: Out<'_, F>,
    merge: impl FnOnce(Option<P>, Option<&C>) -> Option<F>,
) -> StatusCode {
    if out.is_null() {
        return report("out", ArgError::Null { len: None });
    }
    match with_alive_entity(Entity::from(entity), |world, e| {
        let pending = observed_overlay_value::<P>(e, key);
        let live = world.get_component::<C>(e);
        match merge(pending, live.as_deref()) {
            Some(value) => Ok(value),
            None => {
                set_last_error(missing);
                Err(StatusCode::ComponentNotFound)
            }
        }
    }) {
        Ok(value) => {
            out.write(value);
            StatusCode::Ok
        }
        Err(status) => status,
    }
}

/// Records `pending` into the deferred overlay under `key` and invokes
/// `enqueue` when deferred; otherwise applies `immediate` on the live mutable
/// world.
pub fn write_overlaid_or_enqueue<P: Clone + 'static>(
    entity: FfiEntity,
    key: &'static str,
    pending: P,
    enqueue: impl FnOnce(Entity),
    immediate: impl FnOnce(&mut World, Entity) -> StatusCode,
) -> StatusCode {
    let e = Entity::from(entity);
    if is_deferred() {
        return with_alive_entity(e, |_world, e| {
            overlay_record_value(e, key, pending);
            enqueue(e);
            Ok(StatusCode::Ok)
        })
        .unwrap_or_else(|status| status);
    }
    with_alive_entity_mut(e, |world, e| Ok(immediate(world, e))).unwrap_or_else(|status| status)
}

/// Reads a value computed from component `C` on `entity` into `out`,
/// reporting a null `out`, dead entity, missing component, or missing world.
pub fn read_component_out<C: 'static, F>(
    entity: FfiEntity,
    missing: &str,
    out: Out<'_, F>,
    read: impl FnOnce(&C) -> F,
) -> StatusCode {
    if out.is_null() {
        return report("out", ArgError::Null { len: None });
    }
    with_component_or_report(entity, missing, |_world, _e, component| {
        out.write(read(component));
        StatusCode::Ok
    })
}

/// Mutates an existing component `C` on `entity` (or queues the mutation during
/// deferred script dispatch), failing with `ComponentNotFound` if absent.
pub fn write_existing_component_or_defer<C: 'static>(
    entity: FfiEntity,
    missing: &str,
    apply: impl Fn(&mut C) + Send + Sync + 'static,
) -> StatusCode {
    if is_deferred() {
        return with_component_or_report::<C>(entity, missing, |_world, e, _existing| {
            push_world_command(move |world| {
                if let Some(mut component) = world.get_component_mut::<C>(e) {
                    apply(&mut component);
                }
            });
            StatusCode::Ok
        });
    }
    with_component_mut_or_report(entity, missing, |component| {
        apply(component);
        StatusCode::Ok
    })
}

/// Runs `f` on resource `R` inside the bound mutable world after verifying
/// `entity` is alive, reporting `EntityDead`, missing resource, or missing world.
pub fn with_alive_resource_mut<R: Resource>(
    entity: FfiEntity,
    missing: &str,
    f: impl FnOnce(Entity, &mut R) -> StatusCode,
) -> StatusCode {
    with_alive_entity_mut(Entity::from(entity), |world, e| {
        let Some(mut resource) = world.get_resource_mut::<R>() else {
            set_last_error(missing);
            return Err(StatusCode::InternalError);
        };
        Ok(f(e, &mut resource))
    })
    .unwrap_or_else(|status| status)
}
