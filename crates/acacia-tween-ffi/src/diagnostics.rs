use super::{TweenSnapshotFfi, playback::boundary};
use acacia_ffi_abi::{ArgError, Out, out_slice};
use acacia_scripting_core::{StatusCode, ffi::access::read_world, report};

/// Copy active root snapshots in dense storage order. Offset permits bounded
/// caller buffers; callers must not mutate playback between chunks.
///
/// # Safety
/// For nonzero capacity, output holds capacity writable aligned records.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tween_copy_snapshots(
    offset: u32,
    output: *mut TweenSnapshotFfi,
    capacity: u32,
    mut out_count: Out<'_, u32>,
) -> StatusCode {
    boundary(|| {
        if out_count.is_null() {
            return report("out_count", ArgError::Null { len: None });
        }
        // SAFETY: caller supplies capacity writable records for this call.
        let output = match unsafe { out_slice(output, capacity) } {
            Ok(output) => output,
            Err(err) => return report("output", err),
        };
        out_count.reborrow().write(0);
        read_world(|world| {
            let Some(runtime) = world.get_resource::<acacia_tween::Tween>() else {
                return StatusCode::Ok;
            };
            let mut count = 0;
            for (slot, snapshot) in output
                .iter_mut()
                .zip(acacia_tween::engine::tween_snapshots(&runtime).skip(offset as usize))
            {
                slot.write(snapshot.into());
                count += 1;
            }
            out_count.write(count);
            StatusCode::Ok
        })
        .unwrap_or(StatusCode::InternalError)
    })
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct TweenAdvanceDiagnosticFfi {
    pub clock: u8,
    pub phase: u8,
    pub has_error: u8,
    pub last_error: u8,
    pub consecutive_rejections: u64,
    pub discarded_time: f64,
}

/// # Safety
/// For nonzero capacity, output holds capacity writable aligned records.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tween_copy_scheduled_diagnostics(
    output: *mut TweenAdvanceDiagnosticFfi,
    capacity: u32,
    mut out_count: Out<'_, u32>,
) -> StatusCode {
    boundary(|| {
        if out_count.is_null() {
            return report("out_count", ArgError::Null { len: None });
        }
        // SAFETY: caller supplies capacity writable records for this call.
        let output = match unsafe { out_slice(output, capacity) } {
            Ok(output) => output,
            Err(err) => return report("output", err),
        };
        out_count.reborrow().write(0);
        read_world(|world| {
            let mut values = [acacia_tween::TweenAdvanceDiagnostic::default(); 8];
            let count =
                acacia_tween::TweenPlugin::copy_scheduled_diagnostics(world, &mut values[..output.len().min(8)]);
            for (slot, value) in output.iter_mut().zip(&values[..count]) {
                slot.write(TweenAdvanceDiagnosticFfi {
                    clock: acacia_tween::engine::clock_wire_code(value.clock).unwrap_or(3),
                    phase: value.phase as u8,
                    has_error: u8::from(value.last_error.is_some()),
                    last_error: value.last_error.map_or(0, |error| error as u8),
                    consecutive_rejections: value.consecutive_rejections,
                    discarded_time: value.discarded_time,
                });
            }
            out_count.write(count as u32);
            StatusCode::Ok
        })
        .unwrap_or(StatusCode::InternalError)
    })
}
