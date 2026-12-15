use std::path::Path;

use crate::ffi_inspection::{FfiMetricsBackend, FfiMetricsError, FfiMetricsHooks, FfiMetricsSnapshot};

use super::{CoreClrHost, callback::callback_error, managed_types};

type ReadFfiMetricsFn = unsafe extern "C" fn(*mut u8, i32, i32) -> i32;
type SetFfiMetricsEnabledFn = extern "C" fn(i32) -> i32;
type ResetFfiMetricsFn = extern "C" fn() -> i32;

const MAX_RESPONSE_BYTES: i32 = 16 * 1024 * 1024;

struct CoreClrFfiMetrics {
    read: ReadFfiMetricsFn,
    set_enabled: SetFfiMetricsEnabledFn,
    reset: ResetFfiMetricsFn,
}

impl FfiMetricsBackend for CoreClrFfiMetrics {
    fn capture(&self, reset: bool) -> Result<FfiMetricsSnapshot, FfiMetricsError> {
        read_snapshot(self.read, reset)
    }

    fn set_enabled(&self, enabled: bool) -> Result<(), FfiMetricsError> {
        let rc = (self.set_enabled)(i32::from(enabled));
        if rc == 0 {
            Ok(())
        } else {
            Err(FfiMetricsError::SetEnabledFailed { status: rc })
        }
    }

    fn reset(&self) -> Result<(), FfiMetricsError> {
        let rc = (self.reset)();
        if rc == 0 {
            Ok(())
        } else {
            Err(FfiMetricsError::ResetFailed { status: rc })
        }
    }
}

impl CoreClrHost {
    pub fn resolve_ffi_metrics_hooks(&self, engine_dll: &Path) -> Result<FfiMetricsHooks, FfiMetricsError> {
        let play_type = managed_types::PLAY_MODE_RUNTIME;
        // SAFETY: each `PlayModeRuntime` method is decorated with
        // `[UnmanagedCallersOnly]` matching the exact function pointer signature.
        unsafe {
            let read: ReadFfiMetricsFn = self
                .runtime
                .get_function_pointer(engine_dll, play_type, "ReadFfiMetrics")
                .map_err(callback_error(play_type, "ReadFfiMetrics"))
                .map_err(|source| FfiMetricsError::ResolveHook { hook: "reader", source })?;
            let set_enabled: SetFfiMetricsEnabledFn = self
                .runtime
                .get_function_pointer(engine_dll, play_type, "SetFfiMetricsEnabled")
                .map_err(callback_error(play_type, "SetFfiMetricsEnabled"))
                .map_err(|source| FfiMetricsError::ResolveHook { hook: "toggle", source })?;
            let reset: ResetFfiMetricsFn = self
                .runtime
                .get_function_pointer(engine_dll, play_type, "ResetFfiMetrics")
                .map_err(callback_error(play_type, "ResetFfiMetrics"))
                .map_err(|source| FfiMetricsError::ResolveHook { hook: "reset", source })?;
            Ok(FfiMetricsHooks::new(CoreClrFfiMetrics {
                read,
                set_enabled,
                reset,
            }))
        }
    }
}

fn read_snapshot(read: ReadFfiMetricsFn, reset: bool) -> Result<FfiMetricsSnapshot, FfiMetricsError> {
    let reset_flag = i32::from(reset);
    // SAFETY: passing null pointer and 0 capacity computes and stages the JSON snapshot
    // on the current thread without writing into memory.
    let required = unsafe { read(std::ptr::null_mut(), 0, reset_flag) };
    if !(1..=MAX_RESPONSE_BYTES).contains(&required) {
        return Err(FfiMetricsError::InvalidSnapshotLength { length: required });
    }
    let mut bytes = vec![0; required as usize];
    // SAFETY: `bytes` holds `required` writable bytes matching the capacity passed.
    let copied = unsafe { read(bytes.as_mut_ptr(), required, 0) };
    if copied != required {
        return Err(FfiMetricsError::SnapshotLengthChanged {
            expected: required,
            actual: copied,
        });
    }
    serde_json::from_slice(&bytes).map_err(FfiMetricsError::InvalidSnapshot)
}
