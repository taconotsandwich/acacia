use std::path::Path;

use crate::ffi_inspection::{FfiMetricsBackend, FfiMetricsHooks, FfiMetricsSnapshot};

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
    fn capture(&self, reset: bool) -> Result<FfiMetricsSnapshot, String> {
        read_snapshot(self.read, reset)
    }

    fn set_enabled(&self, enabled: bool) -> Result<(), String> {
        let rc = (self.set_enabled)(i32::from(enabled));
        if rc == 0 {
            Ok(())
        } else {
            Err(format!("SetFfiMetricsEnabled failed with status {rc}"))
        }
    }

    fn reset(&self) -> Result<(), String> {
        let rc = (self.reset)();
        if rc == 0 {
            Ok(())
        } else {
            Err(format!("ResetFfiMetrics failed with status {rc}"))
        }
    }
}

impl CoreClrHost {
    pub fn resolve_ffi_metrics_hooks(&self, engine_dll: &Path) -> Result<FfiMetricsHooks, String> {
        let play_type = managed_types::PLAY_MODE_RUNTIME;
        // SAFETY: each `PlayModeRuntime` method is decorated with
        // `[UnmanagedCallersOnly]` matching the exact function pointer signature.
        unsafe {
            let read: ReadFfiMetricsFn = self
                .runtime
                .get_function_pointer(engine_dll, play_type, "ReadFfiMetrics")
                .map_err(callback_error(play_type, "ReadFfiMetrics"))
                .map_err(|error| format!("resolve FFI metrics reader: {error}"))?;
            let set_enabled: SetFfiMetricsEnabledFn = self
                .runtime
                .get_function_pointer(engine_dll, play_type, "SetFfiMetricsEnabled")
                .map_err(callback_error(play_type, "SetFfiMetricsEnabled"))
                .map_err(|error| format!("resolve FFI metrics toggle: {error}"))?;
            let reset: ResetFfiMetricsFn = self
                .runtime
                .get_function_pointer(engine_dll, play_type, "ResetFfiMetrics")
                .map_err(callback_error(play_type, "ResetFfiMetrics"))
                .map_err(|error| format!("resolve FFI metrics reset: {error}"))?;
            Ok(FfiMetricsHooks::new(CoreClrFfiMetrics {
                read,
                set_enabled,
                reset,
            }))
        }
    }
}

fn read_snapshot(read: ReadFfiMetricsFn, reset: bool) -> Result<FfiMetricsSnapshot, String> {
    let reset_flag = i32::from(reset);
    // SAFETY: passing null pointer and 0 capacity computes and stages the JSON snapshot
    // on the current thread without writing into memory.
    let required = unsafe { read(std::ptr::null_mut(), 0, reset_flag) };
    if !(1..=MAX_RESPONSE_BYTES).contains(&required) {
        return Err(format!("invalid FFI metrics snapshot length {required}"));
    }
    let mut bytes = vec![0; required as usize];
    // SAFETY: `bytes` holds `required` writable bytes matching the capacity passed.
    let copied = unsafe { read(bytes.as_mut_ptr(), required, 0) };
    if copied != required {
        return Err(format!(
            "FFI metrics snapshot length changed from {required} to {copied}"
        ));
    }
    serde_json::from_slice(&bytes).map_err(|error| format!("invalid FFI metrics snapshot: {error}"))
}
