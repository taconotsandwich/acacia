use super::names::name;
use super::provider_state::lock;
use super::providers::stream;
use crate::ffi_types::FfiControlValue;
use acacia_input::provider::InputProvider;
use acacia_input::{ControlId, DeviceId, InputResource, RawInputEvent};
use acacia_scripting_core::abi::{IdIn, In, required, utf8};
use acacia_scripting_core::ffi::access::read_resource;
use acacia_scripting_core::{StatusCode, report};

fn control(
    context: u64,
    device: u32,
    path: u32,
) -> Option<(super::provider_state::Shared, String, acacia_input::ActionValueType)> {
    let shared = stream(context, device)?;
    let (path, kind) = read_resource::<InputResource, _>(|input| {
        let path = name(input, path)?;
        let control = input.layouts().control(path)?;
        let device = input.providers.devices().iter().find(|d| d.id.0 == device)?;
        if !input.layouts().is(&device.layout, control.layout) {
            return None;
        }
        Some((path.to_owned(), control.control.value.value_type()))
    })
    .ok()
    .flatten()?;
    Some((shared, path, kind))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_provider_write(
    context: u64,
    device: u32,
    path: u32,
    value: In<'_, FfiControlValue>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let value = match required(value) {
            Ok(value) => value,
            Err(err) => return report("value", err),
        };
        let Some(shared) = stream(context, device) else {
            return StatusCode::InvalidHandle;
        };
        let kind = read_resource::<InputResource, _>(|input| {
            let control = input.layouts().control(name(input, path)?)?;
            let device = input.providers.devices().iter().find(|d| d.id.0 == device)?;
            input
                .layouts()
                .is(&device.layout, control.layout)
                .then(|| control.control.value.value_type())
        })
        .ok()
        .flatten();
        let Some(kind) = kind else {
            return StatusCode::InvalidArgument;
        };
        if value.value_type != kind.ffi_kind() {
            return StatusCode::InvalidArgument;
        }
        // This export carries no payload, so a custom value that declares bytes is rejected.
        let Some(value) = super::provider_actions::decode_value(value, &[]) else {
            return StatusCode::InvalidArgument;
        };
        lock(&shared).events.push(RawInputEvent {
            device_id: DeviceId(device),
            control: ControlId(path - 1),
            value,
        });
        StatusCode::Ok
    })
}

/// # Safety
/// `label` is null for no label, or points to `label_len` readable bytes.
///
/// A negative `label_len`, or a null `label` with a nonzero `label_len`, is
/// refused with the last error set.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_provider_display(
    context: u64,
    device: u32,
    path: u32,
    label: *const u8,
    label_len: i32,
    glyph: IdIn<'_>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        // A null label clears the label; it is not an empty string.
        let label = if label.is_null() {
            None
        } else {
            // SAFETY: C# passes a non-null `label` as `label_len` readable UTF-8 bytes.
            match unsafe { utf8(label, label_len) } {
                Ok(text) => Some(text),
                Err(err) => return report("label", err),
            }
        };
        let Some((shared, path, _)) = control(context, device, path) else {
            return StatusCode::InvalidArgument;
        };
        let glyph = glyph.map(|bytes| acacia_core::AssetId::from_uuid(uuid::Uuid::from_bytes(*bytes)));
        let mut state = lock(&shared);
        if let Some(label) = label {
            state.metadata.labels.insert(path.clone(), label.to_owned());
        } else {
            state.metadata.labels.remove(&path);
        }
        if let Some(glyph) = glyph {
            state.metadata.glyphs.insert(path.clone(), glyph);
        } else {
            state.metadata.glyphs.remove(&path);
        }
        state.dirty = true;
        StatusCode::Ok
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_provider_usage(context: u64, device: u32, usage: u32, path: u32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let Some((shared, path, kind)) = control(context, device, path) else {
            return StatusCode::InvalidArgument;
        };
        let usage = read_resource::<InputResource, _>(|input| {
            let device = input.providers.devices().iter().find(|entry| entry.id.0 == device)?;
            let usage = name(input, usage)?;
            let declared = input.layouts().get(&device.layout)?.usage(usage)?;
            (declared.control.value.value_type() == kind).then(|| usage.to_owned())
        })
        .ok()
        .flatten();
        let Some(usage) = usage else {
            return StatusCode::InvalidArgument;
        };
        let mut state = lock(&shared);
        state.metadata.usages.insert(usage, path);
        state.dirty = true;
        StatusCode::Ok
    })
}
