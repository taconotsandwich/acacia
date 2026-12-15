use acacia_input::DeviceId;
use acacia_scripting_core::abi::{copy_truncating, query_out_slice};
use acacia_scripting_core::ffi::access::read_resource;
use acacia_scripting_core::report;
use serde::Serialize;
use std::sync::{Arc, Mutex};

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
struct HapticCall {
    device: u32,
    low: f32,
    high: f32,
    duration: f32,
    stopped: bool,
}

#[derive(Clone, Default)]
pub(super) struct HapticLog(Arc<Mutex<Vec<HapticCall>>>);
impl acacia_ecs::Resource for HapticLog {}

impl HapticLog {
    pub(super) fn start(&self, device: DeviceId, low: f32, high: f32, duration: f32) {
        self.0.lock().expect("haptics log lock").push(HapticCall {
            device: device.0,
            low,
            high,
            duration,
            stopped: false,
        });
    }
    pub(super) fn stop(&self, device: DeviceId) {
        self.0.lock().expect("haptics log lock").push(HapticCall {
            device: device.0,
            low: 0.0,
            high: 0.0,
            duration: 0.0,
            stopped: true,
        });
    }
}

/// # Safety
/// `out_ptr` is null or points to `capacity` writable bytes.
///
/// A negative `capacity` is refused with the last error set; a null `out_ptr`
/// is a size query.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_test_world_haptics(out_ptr: *mut u8, capacity: i32) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `out_ptr` as `capacity` writable bytes, or null to query the length.
        let out = match unsafe { query_out_slice(out_ptr, capacity) } {
            Ok(out) => out,
            Err(err) => {
                report("out_ptr", err);
                return 0;
            }
        };
        read_resource::<HapticLog, _>(|log| {
            let text =
                serde_json::to_string(&*log.0.lock().expect("haptics log lock")).expect("finite test rumble values");
            copy_truncating(out, text.as_bytes()).required as i32
        })
        .unwrap_or(0)
    })
}
