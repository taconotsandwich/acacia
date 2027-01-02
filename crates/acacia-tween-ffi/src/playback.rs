use acacia_core::engine::EntityBits;
use acacia_ffi_abi::{ArgError, In, Out, SyncHandleTable, required, slice};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::report;
use std::sync::Arc;
use std::sync::atomic::Ordering;

static LEASES: SyncHandleTable<Arc<PlaybackLease>> = SyncHandleTable::new();

pub(crate) fn get_lease(lease: u64) -> Result<Arc<PlaybackLease>, StatusCode> {
    LEASES
        .with_checked(lease, "tween playback lease", Arc::clone)
        .map_err(StatusCode::from)
}

use acacia_scripting_core::{
    StatusCode,
    ffi::access::{read_world, write_world},
};

use acacia_core::Entity;
use acacia_curve::EaseWire;

use acacia_tween::{
    TweenError, TweenSettings,
    handle::PlaybackLease,
    id::{SlotId, TweenId},
    lifecycle::TweenOutcome,
    runtime::direct::TweenStart,
    runtime::{self, Control},
};

pub(super) use super::error::{boundary, status};
use acacia_tween::wire;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TweenIdFfi {
    pub session: u64,
    pub index: u32,
    pub generation: u32,
}

/// One tween started directly, with a built-in ease. Anything richer goes through
/// a clip definition.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct TweenStartFfi {
    pub entity_bits: u64,
    pub duration: f64,
    pub cycles: u64,
    pub delay: f64,
    pub time_scale: f64,
    pub to_x: f32,
    pub to_y: f32,
    pub to_z: f32,
    pub to_w: f32,
    pub component: u32,
    pub byte_offset: u32,
    /// 0 writes transform `property`, 1 writes the registered field at `component`
    /// and `byte_offset`, 2 only waits and reads no other destination field.
    pub target: u8,
    pub property: u8,
    pub value_shape: u8,
    pub ease_tag: u32,
    pub ease_a: u32,
    pub ease_b: u32,
    pub ease_c: u32,
    pub ease_d: u32,
    pub cycle_mode: u8,
    pub clock: u8,
    pub update_phase: u8,
    pub conflict: u8,
    pub clock_name: [u8; 64],
    pub clock_name_len: u8,
}

impl TweenStartFfi {
    fn decode_clock(&self) -> Result<acacia_tween::TweenClock, TweenError> {
        if self.clock != 3 {
            return wire::clock(self.clock);
        }
        let len = usize::from(self.clock_name_len);
        if len == 0 || len > self.clock_name.len() {
            return Err(TweenError::InvalidValue);
        }
        let name = core::str::from_utf8(&self.clock_name[..len]).map_err(|_| TweenError::InvalidValue)?;
        wire::clock_name(name)
    }

    fn parts(&self) -> Result<(TweenStart, TweenSettings), TweenError> {
        let destination = if self.target == 2 {
            None
        } else {
            let entity = Entity::new(self.entity_bits as u32, (self.entity_bits >> 32) as u32);
            if entity.generation() == 0 {
                return Err(TweenError::MissingBinding);
            }
            let to = crate::value_from_components(self.value_shape, [self.to_x, self.to_y, self.to_z, self.to_w])
                .ok_or(TweenError::InvalidValue)?;
            Some((entity, to))
        };
        let ease = acacia_curve::engine::ease_from_wire(EaseWire {
            tag: self.ease_tag,
            a: self.ease_a,
            b: self.ease_b,
            c: self.ease_c,
            d: self.ease_d,
        })
        .map_err(|_| TweenError::InvalidValue)?;
        let settings = TweenSettings::default()
            .with_ease(ease)
            .with_repeat(acacia_tween::engine::repeat_from_legs(
                self.cycles,
                wire::cycle_mode(self.cycle_mode)?,
            )?)
            .with_delay(self.delay)
            .with_time_scale(self.time_scale)
            .with_clock(self.decode_clock()?)
            .with_update_phase(wire::phase(self.update_phase)?)
            .with_conflict(wire::conflict_policy(self.conflict)?);
        acacia_tween::error::validate_time(self.duration)?;
        acacia_tween::engine::settings_validate(&settings, self.duration)?;
        let start = match (self.target, destination) {
            (0, Some((entity, to))) => {
                let property = wire::transform_property(self.property)?;
                TweenStart::Transform { entity, property, to }
            }
            (1, Some((entity, to))) => TweenStart::Field {
                entity,
                component: acacia_core::ComponentTypeId::from_raw_unchecked(self.component as usize),
                byte_offset: self.byte_offset,
                to,
            },
            (2, None) => TweenStart::Delay,
            _ => return Err(TweenError::InvalidValue),
        };
        Ok((start, settings))
    }
}

/// Start one tween with no clip object or encoded definition, and write its
/// identity to `output`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tween_start(request: In<'_, TweenStartFfi>, mut output: Out<'_, TweenIdFfi>) -> StatusCode {
    boundary(|| {
        if output.is_null() {
            return report("output", ArgError::Null { len: None });
        }
        output.reborrow().write(TweenIdFfi::default());

        let request = match required(request) {
            Ok(value) => value,
            Err(err) => return report("request", err),
        };
        let (start, settings) = match request.parts() {
            Ok(parts) => parts,
            Err(error) => return status(error),
        };
        write_world(|world| match start.play(world, settings, request.duration) {
            Ok(handle) => {
                output.write(handle.id().into());
                StatusCode::Ok
            }
            Err(error) => status(error),
        })
        .unwrap_or(StatusCode::InternalError)
    })
}

impl From<TweenId> for TweenIdFfi {
    fn from(id: TweenId) -> Self {
        let slot = acacia_tween::engine::tween_id_slot(id);
        Self {
            session: acacia_tween::engine::tween_id_session(id),
            index: slot.index,
            generation: slot.generation,
        }
    }
}

fn identity(session: u64, index: u32, generation: u32) -> TweenId {
    acacia_tween::engine::tween_id_new(session, SlotId { index, generation })
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct TweenSnapshotFfi {
    pub elapsed: f64,
    pub duration: f64,
    pub progress: f64,
    pub cycle_progress: f64,
    pub time_scale: f64,
    pub completed_cycles: u64,
    pub session: u64,
    pub index: u32,
    pub generation: u32,
    pub state: u8,
    /// 255 while active; otherwise a TweenOutcome discriminant.
    pub outcome: u8,
    pub is_reversing: u8,
}

impl From<acacia_tween::TweenSnapshot> for TweenSnapshotFfi {
    fn from(snapshot: acacia_tween::TweenSnapshot) -> Self {
        let slot = acacia_tween::engine::tween_id_slot(snapshot.id);
        Self {
            elapsed: snapshot.elapsed,
            duration: snapshot.duration,
            progress: snapshot.progress,
            cycle_progress: snapshot.cycle_progress,
            time_scale: snapshot.time_scale,
            completed_cycles: snapshot.completed_cycles,
            session: acacia_tween::engine::tween_id_session(snapshot.id),
            index: slot.index,
            generation: slot.generation,
            state: snapshot.state as u8,
            outcome: snapshot.result.map_or(255, |r| r.outcome as u8),
            is_reversing: u8::from(snapshot.is_reversing),
        }
    }
}

/// Validate a serialized symbolic clip without requiring an active world.
///
/// # Safety
/// `bytes` points to `length` readable bytes for this call.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tween_clip_validate_definition(bytes: *const u8, length: u32) -> StatusCode {
    boundary(|| {
        if length == 0 || length > 16 * 1024 * 1024 {
            return StatusCode::InvalidArgument;
        }
        // SAFETY: caller supplies length readable bytes, bounded to fit isize.
        let bytes = match unsafe { slice(bytes, length) } {
            Ok(bytes) => bytes,
            Err(err) => return report("bytes", err),
        };
        acacia_tween::engine::clip_deserialize(bytes).map_or_else(status, |_| StatusCode::Ok)
    })
}

/// Create one playback from a versioned flat clip description.
///
/// # Safety
/// `bytes` points to `length` readable bytes. `out_id` is writable aligned
/// storage for the new playback's identity. Marker IDs remain owned by the
/// caller on failure, and by playback on success.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tween_clip_play(
    bytes: *const u8,
    length: u32,
    mut out_id: Out<'_, TweenIdFfi>,
) -> StatusCode {
    boundary(|| {
        if out_id.is_null() {
            return report("out_id", ArgError::Null { len: None });
        }
        if length == 0 || length > 16 * 1024 * 1024 {
            return StatusCode::InvalidArgument;
        }
        out_id.reborrow().write(TweenIdFfi::default());

        // SAFETY: caller provides length readable bytes; the bounded length fits isize.
        let bytes = match unsafe { slice(bytes, length) } {
            Ok(bytes) => bytes,
            Err(err) => return report("bytes", err),
        };
        let clip = match wire::decode(bytes) {
            Ok(clip) => clip,
            Err(error) => return status(error),
        };
        write_world(|world| match acacia_tween::engine::clip_play(&clip, world) {
            Ok(handle) => {
                out_id.write(handle.id().into());
                StatusCode::Ok
            }
            Err(error) => status(error),
        })
        .unwrap_or(StatusCode::InternalError)
    })
}

/// Read a live playback's state. `found` is zero once it has retired.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tween_playback_snapshot(
    session: u64,
    index: u32,
    generation: u32,
    output: Out<'_, TweenSnapshotFfi>,
    mut found: Out<'_, u8>,
) -> StatusCode {
    boundary(|| {
        if output.is_null() {
            return report("output", ArgError::Null { len: None });
        }
        if found.is_null() {
            return report("found", ArgError::Null { len: None });
        }
        found.reborrow().write(0);

        let id = identity(session, index, generation);
        read_world(|world| {
            if let Some(snapshot) = runtime::snapshot(world, id) {
                output.write(snapshot.into());
                found.write(1);
            }
            StatusCode::Ok
        })
        .unwrap_or(StatusCode::InternalError)
    })
}

/// Control a playback through the active world. A retired playback ignores
/// every operation; only an identity that never named one is an error.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tween_playback_control(
    session: u64,
    index: u32,
    generation: u32,
    operation: u8,
    value: f64,
) -> StatusCode {
    boundary(|| {
        let control = match operation {
            0 => Control::Pause,
            1 => Control::Resume,
            2 => Control::Terminate(TweenOutcome::Killed),
            3 => Control::Terminate(TweenOutcome::Canceled),
            4 => Control::Complete,
            5 | 6 => {
                if let Err(error) = acacia_tween::error::validate_time(value) {
                    return status(error);
                }
                if operation == 5 {
                    Control::Seek(value)
                } else {
                    let scale = f64::from(value as f32);
                    if let Err(error) = acacia_tween::error::validate_time(scale) {
                        return status(error);
                    }
                    Control::TimeScale(scale)
                }
            }
            _ => return StatusCode::InvalidArgument,
        };
        let handle = acacia_tween::engine::handle_new(identity(session, index, generation));
        write_world(|world| runtime::control(world, &handle, control).map_or_else(status, |()| StatusCode::Ok))
            .unwrap_or(StatusCode::InternalError)
    })
}

/// Attach a managed observer to a live playback and return its lease. Writes a
/// null lease once the playback has retired. Each playback takes one observer.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tween_playback_observe(
    session: u64,
    index: u32,
    generation: u32,
    observer: u64,
    mut out_lease: Out<'_, u64>,
) -> StatusCode {
    boundary(|| {
        if out_lease.is_null() {
            return report("out_lease", ArgError::Null { len: None });
        }
        if observer == 0 {
            return StatusCode::InvalidArgument;
        }
        out_lease.reborrow().write(0);

        let id = identity(session, index, generation);
        write_world(|world| match runtime::observe(world, id) {
            Ok(Some(lease)) => {
                if lease
                    .managed_observer
                    .compare_exchange(0, observer, Ordering::AcqRel, Ordering::Acquire)
                    .is_err()
                {
                    return StatusCode::InvalidArgument;
                }
                let Some(handle) = LEASES.insert(lease) else {
                    return status(TweenError::CapacityExceeded);
                };
                out_lease.write(handle);
                StatusCode::Ok
            }
            Ok(None) => StatusCode::Ok,
            Err(error) => status(error),
        })
        .unwrap_or(StatusCode::InternalError)
    })
}

/// Release one owned lease; does not require an active world or kill playback.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tween_lease_release(lease: u64) -> StatusCode {
    boundary(|| {
        if lease == 0 {
            set_last_error("null tween playback lease handle");
            return StatusCode::InvalidArgument;
        }
        if LEASES.remove(lease).is_some() {
            StatusCode::Ok
        } else {
            set_last_error(&format!("tween playback lease handle {lease} is not live"));
            StatusCode::InvalidHandle
        }
    })
}

/// Read an observed playback's retained state, including after slot reuse or
/// world teardown.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tween_lease_snapshot(lease: u64, output: Out<'_, TweenSnapshotFfi>) -> StatusCode {
    boundary(|| {
        if output.is_null() {
            return report("output", ArgError::Null { len: None });
        }
        let lease = match get_lease(lease) {
            Ok(lease) => lease,
            Err(status) => return status,
        };
        let snapshot = lease.snapshot();
        output.write(snapshot.into());
        StatusCode::Ok
    })
}

/// Interrupt an observed playback from any thread. Operation 7 requests
/// cancellation at the next advance, and operation 8 retires it immediately.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tween_lease_control(lease: u64, operation: u8) -> StatusCode {
    boundary(|| {
        let lease = match get_lease(lease) {
            Ok(lease) => lease,
            Err(status) => return status,
        };
        match operation {
            7 => lease.cancel_requested.store(true, Ordering::Release),
            8 => {
                lease.terminate(TweenOutcome::SessionReset);
            }
            _ => return StatusCode::InvalidArgument,
        }
        StatusCode::Ok
    })
}

/// Advance one native timeline domain. Notifications remain queued until dispatch.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tween_advance(delta: f64, clock: u8, phase: u8) -> StatusCode {
    boundary(|| {
        let clock = match wire::clock(clock) {
            Ok(v) => v,
            Err(e) => return status(e),
        };
        let phase = match wire::phase(phase) {
            Ok(v) => v,
            Err(e) => return status(e),
        };
        write_world(|world| runtime::advance(world, delta, clock, phase).map_or_else(status, |()| StatusCode::Ok))
            .unwrap_or(StatusCode::InternalError)
    })
}

/// Advance one named clock domain. Notifications remain queued until dispatch.
///
/// # Safety
///
/// `name_ptr` must point to `name_len` valid UTF-8 bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tween_advance_clock(
    delta: f64,
    name_ptr: *const u8,
    name_len: i32,
    phase: u8,
) -> StatusCode {
    boundary(|| {
        if name_ptr.is_null() {
            return report("name", ArgError::Null { len: Some(0) });
        }
        // SAFETY: caller provides `name_ptr` pointing to `name_len` valid UTF-8 bytes.
        let name = match unsafe { acacia_ffi_abi::utf8(name_ptr, name_len) } {
            Ok(name) => name,
            Err(err) => return report("name", err),
        };
        let clock = match wire::clock_name(name) {
            Ok(v) => v,
            Err(e) => return status(e),
        };
        let phase = match wire::phase(phase) {
            Ok(v) => v,
            Err(e) => return status(e),
        };
        write_world(|world| runtime::advance(world, delta, clock, phase).map_or_else(status, |()| StatusCode::Ok))
            .unwrap_or(StatusCode::InternalError)
    })
}

/// Flush native notifications without advancing time.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tween_dispatch() -> StatusCode {
    boundary(|| {
        write_world(|world| {
            if runtime::dispatch(world).is_empty() {
                StatusCode::Ok
            } else {
                StatusCode::InternalError
            }
        })
        .unwrap_or(StatusCode::InternalError)
    })
}

/// Advance Manual playback without invoking callbacks or draining notifications.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tween_advance_manual(delta: f64) -> StatusCode {
    boundary(|| {
        write_world(|world| {
            acacia_tween::TweenPlugin::advance_manual(world, delta).map_or_else(status, |()| StatusCode::Ok)
        })
        .unwrap_or(StatusCode::InternalError)
    })
}
