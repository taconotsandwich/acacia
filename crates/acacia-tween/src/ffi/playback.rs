use std::sync::{Arc, atomic::Ordering};

use acacia_scripting_core::{
    StatusCode,
    ffi::access::{read_world, write_world},
};

use acacia_core::Entity;

use crate::{
    TweenError, TweenSettings, TweenValue,
    clip::ClipContent,
    handle::{PlaybackLease, TweenHandle},
    id::{SlotId, TweenId},
    lifecycle::TweenOutcome,
    runtime::{self, Control},
    target::{TargetBinding, TransformProperty},
};

pub(super) use super::error::{boundary, status};
use crate::wire;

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
    pub value_kind: u8,
    pub ease: u8,
    pub cycle_mode: u8,
    pub clock: u8,
    pub update_phase: u8,
    pub conflict: u8,
}

enum DirectStart {
    LocalTransform {
        entity: Entity,
        property: TransformProperty,
        to: TweenValue,
    },
    Node(ClipContent),
}

impl TweenStartFfi {
    fn animation(&self, target: TargetBinding, to: TweenValue) -> DirectStart {
        DirectStart::Node(ClipContent::To {
            target,
            kind: to.kind(),
            from: None,
            to,
            duration: self.duration,
            effect: None,
        })
    }

    fn parts(&self) -> Result<(DirectStart, TweenSettings), TweenError> {
        let destination = if self.target == 2 {
            None
        } else {
            let entity = Entity::new(self.entity_bits as u32, (self.entity_bits >> 32) as u32);
            if entity.generation() == 0 {
                return Err(TweenError::MissingBinding);
            }
            let to = TweenValue::from_components(
                self.value_kind,
                [self.to_x, self.to_y, self.to_z, self.to_w],
            )
            .ok_or(TweenError::InvalidValue)?;
            Some((entity, to))
        };
        let settings = TweenSettings {
            ease: wire::ease::built_in(self.ease)?,
            repeat: crate::TweenRepeat::from_legs(self.cycles, wire::cycle_mode(self.cycle_mode)?)?,
            delay: self.delay,
            time_scale: self.time_scale,
            clock: wire::clock(self.clock)?,
            update_phase: wire::phase(self.update_phase)?,
            conflict: wire::conflict_policy(self.conflict)?,
        };
        crate::error::validate_time(self.duration)?;
        settings.validate(self.duration)?;
        let start = match (self.target, destination) {
            (0, Some((entity, to))) => {
                let property = wire::transform_property(self.property)?;
                if property.is_local() {
                    DirectStart::LocalTransform {
                        entity,
                        property,
                        to,
                    }
                } else {
                    self.animation(TargetBinding::Transform { entity, property }, to)
                }
            }
            (1, Some((entity, to))) => self.animation(
                TargetBinding::Field {
                    entity,
                    component: acacia_core::ComponentTypeId(self.component as usize),
                    byte_offset: self.byte_offset,
                },
                to,
            ),
            (2, None) => DirectStart::Node(ClipContent::Delay(self.duration)),
            _ => return Err(TweenError::InvalidValue),
        };
        Ok((start, settings))
    }

    fn start(
        &self,
        world: &mut acacia_ecs::World,
        start: DirectStart,
        settings: TweenSettings,
    ) -> Result<TweenHandle, TweenError> {
        match start {
            DirectStart::LocalTransform {
                entity,
                property,
                to,
            } => runtime::play_local_transform(
                world,
                entity,
                property,
                to.kind(),
                None,
                to,
                settings,
                self.duration,
            ),
            DirectStart::Node(content) => {
                runtime::play_node(world, content, settings, self.duration)
            }
        }
    }
}

/// Start one tween with no clip object or encoded definition, and write its
/// identity to `output`.
///
/// # Safety
/// `request` is readable and `output` is writable for this call, both aligned.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tween_start(
    request: *const TweenStartFfi,
    output: *mut TweenIdFfi,
) -> StatusCode {
    boundary(|| {
        if request.is_null() || !request.is_aligned() || output.is_null() || !output.is_aligned() {
            return StatusCode::InvalidArgument;
        }
        // SAFETY: caller provides valid writable identity storage.
        unsafe {
            output.write(TweenIdFfi::default());
        }
        // SAFETY: caller provides a valid request for the duration of this call.
        let request = unsafe { &*request };
        let (start, settings) = match request.parts() {
            Ok(parts) => parts,
            Err(error) => return status(error),
        };
        write_world(|world| match request.start(world, start, settings) {
            Ok(handle) => {
                // SAFETY: writes the new identity to the checked output storage.
                unsafe {
                    output.write(handle.id().into());
                }
                StatusCode::Ok
            }
            Err(error) => status(error),
        })
        .unwrap_or(StatusCode::InternalError)
    })
}

impl From<TweenId> for TweenIdFfi {
    fn from(id: TweenId) -> Self {
        Self {
            session: id.session,
            index: id.slot.index,
            generation: id.slot.generation,
        }
    }
}

fn identity(session: u64, index: u32, generation: u32) -> TweenId {
    TweenId::new(session, SlotId { index, generation })
}

#[repr(C)]
#[derive(Clone, Copy)]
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

impl From<crate::TweenSnapshot> for TweenSnapshotFfi {
    fn from(snapshot: crate::TweenSnapshot) -> Self {
        Self {
            elapsed: snapshot.elapsed,
            duration: snapshot.duration,
            progress: snapshot.progress,
            cycle_progress: snapshot.cycle_progress,
            time_scale: snapshot.time_scale,
            completed_cycles: snapshot.completed_cycles,
            session: snapshot.id.session,
            index: snapshot.id.slot.index,
            generation: snapshot.id.slot.generation,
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
pub unsafe extern "C" fn acacia_tween_clip_validate_definition(
    bytes: *const u8,
    length: u32,
) -> StatusCode {
    boundary(|| {
        if bytes.is_null() || length == 0 || length > 16 * 1024 * 1024 {
            return StatusCode::InvalidArgument;
        }
        // SAFETY: caller supplies length readable bytes, bounded to fit isize.
        let bytes = unsafe { core::slice::from_raw_parts(bytes, length as usize) };
        crate::TweenClip::deserialize(bytes).map_or_else(status, |_| StatusCode::Ok)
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
    out_id: *mut TweenIdFfi,
) -> StatusCode {
    boundary(|| {
        if bytes.is_null()
            || out_id.is_null()
            || length == 0
            || length > 16 * 1024 * 1024
            || !out_id.is_aligned()
        {
            return StatusCode::InvalidArgument;
        }
        // SAFETY: caller provides writable aligned identity storage.
        unsafe {
            out_id.write(TweenIdFfi::default());
        }
        // SAFETY: caller provides length readable bytes; the bounded length fits isize.
        let bytes = unsafe { core::slice::from_raw_parts(bytes, length as usize) };
        let clip = match wire::decode(bytes) {
            Ok(clip) => clip,
            Err(error) => return status(error),
        };
        write_world(|world| match clip.play(world) {
            Ok(handle) => {
                // SAFETY: writable output checked above.
                unsafe {
                    out_id.write(handle.id().into());
                }
                StatusCode::Ok
            }
            Err(error) => status(error),
        })
        .unwrap_or(StatusCode::InternalError)
    })
}

/// Read a live playback's state. `found` is zero once it has retired.
///
/// # Safety
/// `output` points to writable aligned TweenSnapshotFfi storage and `found` to
/// writable byte storage.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tween_playback_snapshot(
    session: u64,
    index: u32,
    generation: u32,
    output: *mut TweenSnapshotFfi,
    found: *mut u8,
) -> StatusCode {
    boundary(|| {
        if output.is_null() || !output.is_aligned() || found.is_null() {
            return StatusCode::InvalidArgument;
        }
        // SAFETY: caller provides writable byte storage.
        unsafe {
            found.write(0);
        }
        let id = identity(session, index, generation);
        read_world(|world| {
            if let Some(snapshot) = runtime::snapshot(world, id) {
                // SAFETY: caller provides writable aligned output and byte storage.
                unsafe {
                    output.write(snapshot.into());
                    found.write(1);
                }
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
                if let Err(error) = crate::error::validate_time(value) {
                    return status(error);
                }
                if operation == 5 {
                    Control::Seek(value)
                } else {
                    let scale = f64::from(value as f32);
                    if let Err(error) = crate::error::validate_time(scale) {
                        return status(error);
                    }
                    Control::TimeScale(scale)
                }
            }
            _ => return StatusCode::InvalidArgument,
        };
        let handle = TweenHandle::new(identity(session, index, generation));
        write_world(|world| {
            runtime::control(world, &handle, control).map_or_else(status, |()| StatusCode::Ok)
        })
        .unwrap_or(StatusCode::InternalError)
    })
}

/// Attach a managed observer to a live playback and return its lease. Writes a
/// null lease once the playback has retired. Each playback takes one observer.
///
/// # Safety
/// `out_lease` is writable aligned pointer storage. A returned lease must be
/// released exactly once, and transfers ownership of `observer` to playback.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tween_playback_observe(
    session: u64,
    index: u32,
    generation: u32,
    observer: u64,
    out_lease: *mut *mut u8,
) -> StatusCode {
    boundary(|| {
        if out_lease.is_null() || !out_lease.is_aligned() || observer == 0 {
            return StatusCode::InvalidArgument;
        }
        // SAFETY: caller provides writable aligned pointer storage.
        unsafe {
            out_lease.write(core::ptr::null_mut());
        }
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
                // SAFETY: writable output checked above; into_raw transfers one Arc reference.
                unsafe {
                    out_lease.write(Arc::into_raw(lease).cast_mut().cast());
                }
                StatusCode::Ok
            }
            Ok(None) => StatusCode::Ok,
            Err(error) => status(error),
        })
        .unwrap_or(StatusCode::InternalError)
    })
}

/// Release one owned lease; does not require an active world or kill playback.
///
/// # Safety
/// `lease` is null or an unreleased owned pointer returned by playback_observe.
/// It must not be released concurrently with a read/control using that same ownership.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tween_lease_release(lease: *mut u8) -> StatusCode {
    boundary(|| {
        if lease.is_null() {
            return StatusCode::Ok;
        }
        let lease = lease.cast::<PlaybackLease>();
        if !lease.is_aligned() {
            return StatusCode::InvalidArgument;
        }
        // SAFETY: caller transfers its one live Arc ownership back exactly once.
        drop(unsafe { Arc::from_raw(lease) });
        StatusCode::Ok
    })
}

/// Read an observed playback's retained state, including after slot reuse or
/// world teardown.
///
/// # Safety
/// `lease` is a live owned lease and remains unreleased for this call.
/// `output` points to writable aligned TweenSnapshotFfi storage.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tween_lease_snapshot(
    lease: *const u8,
    output: *mut TweenSnapshotFfi,
) -> StatusCode {
    boundary(|| {
        let lease = lease.cast::<PlaybackLease>();
        if lease.is_null() || !lease.is_aligned() || output.is_null() || !output.is_aligned() {
            return StatusCode::InvalidArgument;
        }
        // SAFETY: live Arc ownership keeps this shared lease valid for the call.
        let lease = unsafe { &*lease };
        let snapshot = lease.snapshot();
        // SAFETY: caller supplies writable aligned output; no references escape.
        unsafe {
            output.write(snapshot.into());
        }
        StatusCode::Ok
    })
}

/// Interrupt an observed playback from any thread. Operation 7 requests
/// cancellation at the next advance, and operation 8 retires it immediately.
///
/// # Safety
/// `lease` is a live owned lease and remains unreleased for this call.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tween_lease_control(lease: *const u8, operation: u8) -> StatusCode {
    boundary(|| {
        let pointer = lease.cast::<PlaybackLease>();
        if pointer.is_null() || !pointer.is_aligned() {
            return StatusCode::InvalidArgument;
        }
        // SAFETY: caller's owned lease remains alive. A new Arc reference pins it
        // across retirement's notifications without borrowing it mutably.
        unsafe {
            Arc::increment_strong_count(pointer);
        }
        // SAFETY: consumes only the additional reference created immediately above.
        let lease = unsafe { Arc::from_raw(pointer) };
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
        write_world(|world| {
            runtime::advance(world, delta, clock, phase).map_or_else(status, |()| StatusCode::Ok)
        })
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
            crate::TweenPlugin::advance_manual(world, delta)
                .map_or_else(status, |()| StatusCode::Ok)
        })
        .unwrap_or(StatusCode::InternalError)
    })
}
