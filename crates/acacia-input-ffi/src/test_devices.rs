use acacia_ffi_abi::utf8;
use acacia_input::InputProvider;
use acacia_input::layout::{LayoutFile, LayoutTable};
use acacia_input::provider::{ControlInfo, InputDeviceDescription, MockProvider, PlatformUserId};
use acacia_input::{InputControlBindingKind, InputDeviceId, InputValue, QueuedInputEvent};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::read_resource;
use acacia_scripting_core::{StatusCode, report};
use serde::Deserialize;
use std::borrow::Cow;
use std::collections::HashMap;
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
    #[serde(default)]
    display_names: HashMap<String, String>,
    #[serde(default)]
    labels: HashMap<String, String>,
    #[serde(default)]
    glyphs: HashMap<String, acacia_core::AssetId>,
    #[serde(default)]
    usages: HashMap<String, String>,
}
#[derive(Deserialize)]
struct TestEvent {
    device: u32,
    path: String,
    button: Option<bool>,
    axis: Option<f32>,
    vector2: Option<[f32; 2]>,
    vector3: Option<[f32; 3]>,
    quaternion: Option<[f32; 4]>,
}

impl TestEvent {
    /// The one value the event carries.
    fn value(&self) -> Option<InputValue> {
        let values = [
            self.button.map(InputValue::Button),
            self.axis.map(InputValue::Axis),
            self.vector2.map(|value| InputValue::Vector2(value.into())),
            self.vector3.map(|value| InputValue::Vector3(value.into())),
            self.quaternion.map(|value| InputValue::Quaternion(value.into())),
        ];
        let mut values = values.into_iter().flatten();
        let value = values.next()?;
        values.next().is_none().then_some(value)
    }
}

/// # Safety
/// `json_ptr` points to `json_len` readable bytes, or `json_len` is 0.
///
/// A negative `json_len`, or a null `json_ptr` with a nonzero `json_len`, is
/// refused with the last error set.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_test_world_device_frame(json_ptr: *const u8, json_len: i32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `json_ptr` as `json_len` readable UTF-8 bytes.
        let json = match unsafe { utf8(json_ptr, json_len) } {
            Ok(json) => json,
            Err(err) => return report("json_ptr", err),
        };
        let frame: DeviceFrame = match serde_json::from_str(json) {
            Ok(frame) => frame,
            Err(error) => {
                set_last_error(&error.to_string());
                return StatusCode::InvalidArgument;
            }
        };
        let mut devices = Vec::new();
        for device in &frame.devices {
            let Some(layout) = LAYOUTS.get(&device.layout) else {
                return StatusCode::InvalidArgument;
            };
            let controls = layout
                .controls()
                .into_iter()
                .map(|resolved| {
                    let value = resolved.control.value.value_type();
                    let binding = match value {
                        acacia_input::InputValueKind::Button => InputControlBindingKind::Button,
                        acacia_input::InputValueKind::Axis => InputControlBindingKind::Axis,
                        acacia_input::InputValueKind::Vector2 => InputControlBindingKind::Vector2,
                        _ => InputControlBindingKind::None,
                    };
                    ControlInfo::typed(&resolved.control.name, binding, value)
                })
                .collect();
            devices.push(InputDeviceDescription {
                id: InputDeviceId(device.id),
                layout: (layout.name()).into(),
                name: device.name.clone(),
                platform_user: PlatformUserId::new(device.platform_user),
                controls,
            });
        }
        let mut provider = MockProvider::with_devices(devices);
        for event in frame.events {
            let Some(value) = event.value() else {
                return StatusCode::InvalidArgument;
            };
            provider.enqueue(QueuedInputEvent {
                device_id: InputDeviceId(event.device),
                control_path: event.path.into(),
                value,
            });
        }
        let provider = DisplayProvider {
            inner: provider,
            metadata: frame.devices,
            haptics: read_resource::<super::test_haptics::HapticLog, _>(Clone::clone).unwrap_or_default(),
        };
        let status = crate::write_input(|input| {
            if input.layouts().get("TestPad").is_none() {
                input.add_layouts([test_pad_layout()]).expect("valid test layout");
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
        .unwrap_or(StatusCode::InternalError);
        if status == StatusCode::Ok {
            let _ = acacia_scripting_core::ffi::access::write_world(|world| {
                crate::common::publish_world_input_events(world);
            });
        }
        status
    })
}

struct DisplayProvider {
    inner: MockProvider,
    metadata: Vec<TestDevice>,
    haptics: super::test_haptics::HapticLog,
}

impl DisplayProvider {
    fn metadata(&self, id: InputDeviceId) -> Option<&TestDevice> {
        self.metadata.iter().find(|device| device.id == id.0)
    }
}

impl InputProvider for DisplayProvider {
    fn poll(
        &mut self,
        events: &mut Vec<acacia_input::RawInputEvent>,
        text: &mut Vec<acacia_input::raw::TextInputEvent>,
        controls: &mut acacia_input::ControlPathInterner,
    ) {
        self.inner.poll(events, text, controls);
    }
    fn devices(&self) -> &[InputDeviceDescription] {
        self.inner.devices()
    }
    fn set_haptics(&mut self, id: InputDeviceId, low: f32, high: f32, duration: f32) {
        self.haptics.start(id, low, high, duration);
    }
    fn stop_haptics(&mut self, id: InputDeviceId) {
        self.haptics.stop(id);
    }
    fn set_trigger_haptics(&mut self, id: InputDeviceId, left: f32, right: f32, duration: f32) {
        self.haptics.triggers(id, left, right, duration);
    }
    fn set_trigger_effect(
        &mut self,
        id: InputDeviceId,
        trigger: acacia_input::GamepadTrigger,
        effect: acacia_input::InputTriggerEffect,
    ) {
        self.haptics.trigger_effect(id, trigger, effect);
    }
    fn set_light_bar_color(&mut self, id: InputDeviceId, color: acacia_core::Color) {
        self.haptics.light_bar(id, color);
    }
    fn display_name(&self, id: InputDeviceId, control: &str) -> Option<Cow<'_, str>> {
        let device = self.metadata(id)?;
        device
            .display_names
            .get(control)
            .or_else(|| control.strip_prefix("Keyboard/").and_then(|key| device.labels.get(key)))
            .map(|name| Cow::Borrowed(name.as_str()))
    }
    fn glyph(&self, id: InputDeviceId, control: &str) -> Option<acacia_core::AssetId> {
        self.metadata(id)?.glyphs.get(control).copied()
    }
    fn usage_control(&self, id: InputDeviceId, usage: &str) -> Option<&str> {
        self.metadata(id)?.usages.get(usage).map(String::as_str)
    }
}
