//! Shared path buffer writing, async path handle table, world resource
//! queries, and agent FFI helpers used by 2D and 3D navigation FFI.

use std::mem::MaybeUninit;

use acacia_core::Entity;
use acacia_ecs::Resource;
use acacia_ffi_abi::{ArgError, Out, SyncHandleTable, query_out_slice, write_iter};
use acacia_navigation::component::NavAgentError;
use acacia_navigation::path::{NavPath, NavPoint};
use acacia_scripting_core::checked_write::write_component;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_resource_optional, read_world, write_component_or_report, write_world};
use acacia_scripting_core::{FfiEntity, StatusCode, report};

use crate::status::{
    ERROR_INVALID_ARG, ERROR_INVALID_HANDLE, ERROR_NO_WORLD, ERROR_PENDING, FFI_ERROR, FFI_FALSE, FFI_TRUE, TRUNCATED,
    ffi_bool,
};

/// Copies what fits of `path` into `out_waypoints` and records its counts and
/// completion metadata.
///
/// Returns the waypoint count written, or [`TRUNCATED`] when `path` contains
/// more waypoints than `capacity`. `out_count` always receives the full length.
pub fn write_path_into_buffer<V: NavPoint, F>(
    path: &NavPath<V>,
    out_waypoints: &mut [MaybeUninit<F>],
    capacity: u32,
    out_count: Out<'_, u32>,
    out_is_complete: Out<'_, u8>,
    out_total_length: Out<'_, f32>,
    mut to_ffi: impl FnMut(V) -> F,
) -> i32 {
    let waypoints = path.waypoints();
    let _ = write_iter(out_waypoints, waypoints.iter().copied().map(&mut to_ffi));
    out_count.write(waypoints.len() as u32);
    out_is_complete.write(path.is_complete() as u8);
    out_total_length.write(path.total_length());
    if waypoints.len() > capacity as usize {
        TRUNCATED
    } else {
        waypoints.len() as i32
    }
}

/// State of an async pathfind entry; promotes `Pending` to `Ready` on first
/// successful `try_take` so subsequent buffer-sizing retries read the same path.
pub enum AsyncPathState<V, H> {
    Pending(H),
    Ready(NavPath<V>),
}

/// Async pathfind handles behind generational ids, none of which is ever 0.
pub struct AsyncPathTable<V, H>(SyncHandleTable<AsyncPathState<V, H>>);

impl<V, H> AsyncPathTable<V, H> {
    /// Creates an empty handle registry usable inside a `static`.
    #[must_use]
    pub const fn new() -> Self {
        Self(SyncHandleTable::new())
    }

    /// Registers a pending async handle and returns its id, or records why
    /// there is none and returns `0`.
    pub fn insert(&self, handle: H) -> u64 {
        self.0
            .insert_or_error(AsyncPathState::Pending(handle), "every async path handle is in use")
    }

    /// Returns whether `handle` has completed, or `false` when not live.
    pub fn is_complete(&self, handle: u64, poll_done: impl FnOnce(&H) -> bool) -> bool {
        self.0
            .with_mut(handle, |entry| match entry {
                AsyncPathState::Ready(_) => true,
                AsyncPathState::Pending(pending) => poll_done(pending),
            })
            .unwrap_or(false)
    }

    /// Promotes a completed handle to `Ready` and writes its path into caller
    /// storage, following [`write_path_into_buffer`].
    ///
    /// # Safety
    ///
    /// `out_waypoints` must point to `out_capacity` writable slots or be null
    /// to query only `out_count`.
    #[allow(clippy::too_many_arguments)]
    pub unsafe fn try_take<F>(
        &self,
        handle: u64,
        out_waypoints: *mut F,
        out_capacity: u32,
        out_count: Out<'_, u32>,
        out_is_complete: Out<'_, u8>,
        out_total_length: Out<'_, f32>,
        try_take_pending: impl FnOnce(&mut H) -> Option<NavPath<V>>,
        to_ffi: impl FnMut(V) -> F,
    ) -> i32
    where
        V: NavPoint,
    {
        // SAFETY: caller ensures `out_waypoints` addresses `out_capacity` writable slots, or is null.
        let out_waypoints = match unsafe { query_out_slice(out_waypoints, out_capacity) } {
            Ok(out) => out,
            Err(err) => {
                report("out_waypoints", err);
                return ERROR_INVALID_ARG;
            }
        };
        self.0
            .with_mut(handle, |entry| {
                if let AsyncPathState::Pending(pending) = entry {
                    match try_take_pending(pending) {
                        Some(path) => *entry = AsyncPathState::Ready(path),
                        None => return ERROR_PENDING,
                    }
                }
                match entry {
                    AsyncPathState::Ready(path) => write_path_into_buffer(
                        path,
                        out_waypoints,
                        out_capacity,
                        out_count,
                        out_is_complete,
                        out_total_length,
                        to_ffi,
                    ),
                    AsyncPathState::Pending(_) => ERROR_PENDING,
                }
            })
            .unwrap_or(ERROR_INVALID_HANDLE)
    }

    /// Destroys an async path handle. `0` and unknown ids are no-ops.
    pub fn remove(&self, handle: u64) {
        let _ = self.0.remove(handle);
    }
}

impl<V, H> Default for AsyncPathTable<V, H> {
    fn default() -> Self {
        Self::new()
    }
}

/// Runs `query` against resource `W` on the active world, reporting missing
/// world or resource in the error buffer and mapping to `ERROR_NO_WORLD` /
/// `ERROR_INVALID_ARG`.
pub fn query_world_resource<W: Resource, T>(missing_resource: &str, query: impl FnOnce(&W) -> T) -> Result<T, i32> {
    match read_resource_optional::<W, _>(query) {
        Some(Some(value)) => Ok(value),
        Some(None) => {
            set_last_error(missing_resource);
            Err(ERROR_INVALID_ARG)
        }
        None => {
            set_last_error("no world pointer set");
            Err(ERROR_NO_WORLD)
        }
    }
}

/// Runs `query` against resource `W` for `u8`-returning entry points.
pub fn sample_world_resource<W: Resource, T>(missing_resource: &str, query: impl FnOnce(&W) -> T) -> Result<T, u8> {
    query_world_resource::<W, T>(missing_resource, query).map_err(|_| FFI_ERROR)
}

/// Calls `acacia_scripting_core::ffi::access::write_component_or_report` and
/// converts the `u8` answer into `FFI_TRUE`/`FFI_FALSE`/`FFI_ERROR`.
pub fn agent_set_destination<A: 'static>(
    entity: FfiEntity,
    missing_agent: &str,
    update: impl FnOnce(&mut A) -> Result<bool, NavAgentError>,
) -> u8 {
    match write_component_or_report::<A, _>(Entity::from(entity), missing_agent, update) {
        Ok(Ok(changed)) => ffi_bool(changed),
        Ok(Err(error)) => {
            set_last_error(&error.to_string());
            FFI_ERROR
        }
        Err(_) => FFI_ERROR,
    }
}

/// Changes an agent component through `checked_write` and returns a `StatusCode`.
pub fn agent_mutate<A: acacia_ecs::Component + Clone>(
    entity: FfiEntity,
    overlay_key: &'static str,
    missing_agent: &str,
    mutate: impl Fn(&mut A) + Send + Sync + 'static,
) -> StatusCode {
    write_component::<A, _, &'static str>(
        Entity::from(entity),
        overlay_key,
        missing_agent,
        |_| Ok(()),
        move |agent, ()| mutate(agent),
    )
}

/// Moves an entity possessing agent component `A` by modifying its local
/// transform `L`.
pub fn agent_move<A: 'static, L: 'static>(
    entity: FfiEntity,
    missing_agent: &str,
    missing_transform: &str,
    apply: impl FnOnce(&mut L),
) -> StatusCode {
    let e = Entity::from(entity);
    match write_world(|world| {
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        if world.get_component::<A>(e).is_none() {
            set_last_error(missing_agent);
            return StatusCode::ComponentNotFound;
        }
        match world.get_component_mut::<L>(e) {
            Some(mut local) => {
                apply(&mut local);
                StatusCode::Ok
            }
            None => {
                set_last_error(missing_transform);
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

/// Reads a vector/struct field from agent `A` into `out`, returning
/// `FFI_TRUE` on success or `FFI_ERROR` on null `out`, missing component, or
/// missing world.
pub fn read_agent_out<A: 'static, F>(
    entity: FfiEntity,
    out: Out<'_, F>,
    missing_agent: &str,
    read: impl FnOnce(&A) -> F,
) -> u8 {
    if out.is_null() {
        report("out", ArgError::Null { len: None });
        return FFI_ERROR;
    }
    let e = Entity::from(entity);
    match read_world(|world| world.get_component::<A>(e).map(|agent| read(&agent))) {
        Some(Some(value)) => {
            out.write(value);
            FFI_TRUE
        }
        Some(None) => {
            set_last_error(missing_agent);
            FFI_ERROR
        }
        None => {
            set_last_error("no world pointer set");
            FFI_ERROR
        }
    }
}

/// Reads a boolean query from agent `A`, returning `FFI_TRUE`, `FFI_FALSE`, or
/// `FFI_ERROR`.
pub fn read_agent_bool<A: 'static>(entity: FfiEntity, missing_agent: &str, read: impl FnOnce(&A) -> bool) -> u8 {
    let e = Entity::from(entity);
    match read_world(|world| world.get_component::<A>(e).map(|agent| read(&agent))) {
        Some(Some(flag)) => ffi_bool(flag),
        Some(None) => {
            set_last_error(missing_agent);
            FFI_ERROR
        }
        None => {
            set_last_error("no world pointer set");
            FFI_ERROR
        }
    }
}

/// Reads an optional value from agent `A`: writes `out` and returns `FFI_TRUE`
/// if present, `FFI_FALSE` when agent exists without a value, or `FFI_ERROR`.
pub fn read_agent_option<A: 'static, F>(
    entity: FfiEntity,
    out: Out<'_, F>,
    out_name: &'static str,
    missing_agent: &str,
    read: impl FnOnce(&A) -> Option<F>,
) -> u8 {
    if out.is_null() {
        report(out_name, ArgError::Null { len: None });
        return FFI_ERROR;
    }
    let e = Entity::from(entity);
    let snapshot = read_world(|world| world.get_component::<A>(e).map(|agent| read(&agent)));
    match snapshot {
        Some(Some(Some(value))) => {
            out.write(value);
            FFI_TRUE
        }
        Some(Some(None)) => FFI_FALSE,
        Some(None) => {
            set_last_error(missing_agent);
            FFI_ERROR
        }
        None => {
            set_last_error("no world pointer set");
            FFI_ERROR
        }
    }
}

/// Reads an `f32` metric from agent `A`, returning `f32::NAN` and setting the
/// error buffer when the component or world is missing.
pub fn read_agent_f32<A: 'static>(entity: FfiEntity, missing_agent: &str, read: impl FnOnce(&A) -> f32) -> f32 {
    let e = Entity::from(entity);
    match read_world(|world| world.get_component::<A>(e).map(|agent| read(&agent))) {
        Some(Some(distance)) => distance,
        Some(None) => {
            set_last_error(missing_agent);
            f32::NAN
        }
        None => {
            set_last_error("no world pointer set");
            f32::NAN
        }
    }
}

/// Reads an agent's cached `NavPath<V>` into caller buffer storage.
///
/// # Safety
///
/// `out_waypoints` must point to `out_capacity` writable slots or be null to
/// ask only for `out_count`.
#[allow(clippy::too_many_arguments)]
pub unsafe fn read_agent_path<A: 'static, V: NavPoint, F>(
    entity: FfiEntity,
    out_waypoints: *mut F,
    out_capacity: u32,
    out_count: Out<'_, u32>,
    out_is_complete: Out<'_, u8>,
    out_total_length: Out<'_, f32>,
    get_path: impl FnOnce(&A) -> NavPath<V>,
    to_ffi: impl FnMut(V) -> F,
) -> i32 {
    // SAFETY: caller ensures `out_waypoints` addresses `out_capacity` writable slots, or is null.
    let out_waypoints = match unsafe { query_out_slice(out_waypoints, out_capacity) } {
        Ok(out) => out,
        Err(err) => {
            report("out_waypoints", err);
            return ERROR_INVALID_ARG;
        }
    };
    let e = Entity::from(entity);
    let path_owned = read_world(|world| world.get_component::<A>(e).map(|agent| get_path(&agent)));
    match path_owned {
        Some(Some(path)) => write_path_into_buffer(
            &path,
            out_waypoints,
            out_capacity,
            out_count,
            out_is_complete,
            out_total_length,
            to_ffi,
        ),
        Some(None) => ERROR_INVALID_ARG,
        None => ERROR_NO_WORLD,
    }
}
