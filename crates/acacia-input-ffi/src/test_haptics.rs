use acacia_ffi_abi::{copy_truncating, query_out_slice};
use acacia_input::{GamepadTrigger, InputDeviceId, InputTriggerEffect};
use acacia_scripting_core::ffi::access::read_resource;
use acacia_scripting_core::report;
use serde::Serialize;
use std::sync::{Arc, Mutex};

/// One haptics call a test provider received. `Output` names what it drove:
/// `Motors` (or a stop, with `Stopped`), `Triggers`, whose left and right
/// motors are `Low` and `High`, `TriggerEffect` or `LightBar`.
#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
struct HapticCall {
    device: u32,
    output: &'static str,
    low: f32,
    high: f32,
    duration: f32,
    stopped: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    trigger: Option<GamepadTrigger>,
    #[serde(skip_serializing_if = "Option::is_none")]
    effect: Option<InputTriggerEffect>,
    #[serde(skip_serializing_if = "Option::is_none")]
    color: Option<[f32; 3]>,
}

impl HapticCall {
    fn new(device: InputDeviceId, output: &'static str) -> Self {
        Self {
            device: device.0,
            output,
            low: 0.0,
            high: 0.0,
            duration: 0.0,
            stopped: false,
            trigger: None,
            effect: None,
            color: None,
        }
    }
}

#[derive(Clone, Default)]
pub(super) struct HapticLog(Arc<Mutex<Vec<HapticCall>>>);
impl acacia_ecs::Resource for HapticLog {}

impl HapticLog {
    fn push(&self, call: HapticCall) {
        self.0.lock().expect("haptics log lock").push(call);
    }
    pub(super) fn start(&self, device: InputDeviceId, low: f32, high: f32, duration: f32) {
        self.push(HapticCall {
            low,
            high,
            duration,
            ..HapticCall::new(device, "Motors")
        });
    }
    pub(super) fn stop(&self, device: InputDeviceId) {
        self.push(HapticCall {
            stopped: true,
            ..HapticCall::new(device, "Motors")
        });
    }
    pub(super) fn triggers(&self, device: InputDeviceId, left: f32, right: f32, duration: f32) {
        self.push(HapticCall {
            low: left,
            high: right,
            duration,
            ..HapticCall::new(device, "Triggers")
        });
    }
    pub(super) fn trigger_effect(&self, device: InputDeviceId, trigger: GamepadTrigger, effect: InputTriggerEffect) {
        self.push(HapticCall {
            trigger: Some(trigger),
            effect: Some(effect),
            ..HapticCall::new(device, "TriggerEffect")
        });
    }
    pub(super) fn light_bar(&self, device: InputDeviceId, color: acacia_core::Color) {
        self.push(HapticCall {
            color: Some([color.r(), color.g(), color.b()]),
            ..HapticCall::new(device, "LightBar")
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
    acacia_ffi_abi::guard(|| {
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
