use super::helpers::decode_str;
use acacia_input::layout::{LayoutFile, LayoutTable};
use acacia_input::provider::{ControlInfo, DeviceInfo, MockProvider, PlatformUserId};
use acacia_input::{ActionValue, ControlBindingKind, DeviceId, InputResource, QueuedInputEvent};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_resource;
use acacia_scripting_core::StatusCode;
use serde::Deserialize;
use std::sync::LazyLock;

fn test_pad_layout() -> LayoutFile {
    use acacia_input::layout::{LayoutControl, LayoutValue};
    LayoutFile {
        name: "TestPad".to_owned(),
        extends: Some("Gamepad".to_owned()),
        controls: vec![
            LayoutControl {
                name: "Touchpad".to_owned(),
                value: LayoutValue::Vector2,
                usages: Vec::new(),
            },
            LayoutControl {
                name: "TouchpadPress".to_owned(),
                value: LayoutValue::Button,
                usages: vec!["Menu".to_owned()],
            },
            LayoutControl {
                name: "Trigger".to_owned(),
                value: LayoutValue::Axis,
                usages: Vec::new(),
            },
        ],
    }
}

static LAYOUTS: LazyLock<LayoutTable> = LazyLock::new(|| {
    acacia_input::layouts::builtin_layouts()
        .with([test_pad_layout()])
        .expect("valid test layouts")
});

#[derive(Deserialize)]
struct DeviceFrame {
    devices: Vec<TestDevice>,
    #[serde(default)]
    events: Vec<TestEvent>,
}
#[derive(Deserialize)]
struct TestDevice {
    id: u32,
    layout: String,
    name: String,
    #[serde(default)]
    platform_user: u64,
}
#[derive(Deserialize)]
struct TestEvent {
    device: u32,
    path: String,
    button: Option<bool>,
    axis: Option<f32>,
    vector2: Option<[f32; 2]>,
}

/// # Safety
/// `json_ptr` points to `json_len` UTF-8 bytes.
#[no_mangle]
pub unsafe extern "C" fn acacia_input_test_world_device_frame(
    json_ptr: *const u8,
    json_len: i32,
) -> StatusCode {
    let Some(json) = (unsafe { decode_str(json_ptr, json_len) }) else {
        return StatusCode::InvalidArgument;
    };
    let frame: DeviceFrame = match serde_json::from_str(json) {
        Ok(frame) => frame,
        Err(error) => {
            set_last_error(&error.to_string());
            return StatusCode::InvalidArgument;
        }
    };
    let mut devices = Vec::new();
    for device in frame.devices {
        let Some(layout) = LAYOUTS.get(&device.layout) else {
            return StatusCode::InvalidArgument;
        };
        let controls = layout
            .controls()
            .into_iter()
            .map(|resolved| {
                let value = resolved.control.value.value_type();
                let binding = match value {
                    acacia_input::ActionValueType::Button => ControlBindingKind::Button,
                    acacia_input::ActionValueType::Axis => ControlBindingKind::Axis,
                    acacia_input::ActionValueType::Vector2 => ControlBindingKind::Vector2,
                    _ => ControlBindingKind::None,
                };
                ControlInfo::typed(&resolved.control.name, binding, value)
            })
            .collect();
        devices.push(DeviceInfo {
            id: DeviceId(device.id),
            layout: layout.name(),
            name: device.name,
            platform_user: PlatformUserId::new(device.platform_user),
            controls,
        });
    }
    let mut provider = MockProvider::with_devices(devices);
    for event in frame.events {
        let value = match (event.button, event.axis, event.vector2) {
            (Some(value), None, None) => ActionValue::Bool(value),
            (None, Some(value), None) => ActionValue::Axis(value),
            (None, None, Some(value)) => ActionValue::Vector2(value),
            _ => return StatusCode::InvalidArgument,
        };
        provider.enqueue(QueuedInputEvent {
            device_id: DeviceId(event.device),
            control_path: event.path.into(),
            value,
        });
    }
    write_resource::<InputResource, _>(|input| {
        if input.layouts().get("TestPad").is_none() {
            input
                .add_layouts([test_pad_layout()])
                .expect("valid test layout");
        }
        input.set_provider(Box::new(provider));
        match input.poll_tick(1.0 / 60.0) {
            Ok(()) => StatusCode::Ok,
            Err(error) => {
                set_last_error(&error.to_string());
                StatusCode::InvalidArgument
            }
        }
    })
    .unwrap_or(StatusCode::InternalError)
}
