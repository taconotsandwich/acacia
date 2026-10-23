use super::helpers::decode_str;
use super::names::name;
use super::provider_state::lock;
use super::providers::stream;
use acacia_input::provider::InputProvider;
use acacia_input::{ActionValue, ControlId, DeviceId, InputResource, RawInputEvent};
use acacia_scripting_core::ffi::access::read_resource;
use acacia_scripting_core::{FfiControlValue, StatusCode};

fn control(
    context: u64,
    device: u32,
    path: u32,
) -> Option<(
    super::provider_state::Shared,
    String,
    acacia_input::ActionValueType,
)> {
    let shared = stream(context, device)?;
    let (path, kind) = read_resource::<InputResource, _>(|input| {
        let path = name(input, path)?;
        let control = input.layouts().control(path)?;
        let device = input
            .providers
            .devices()
            .iter()
            .find(|d| d.id.0 == device)?;
        if !input.layouts().is(&device.layout, control.layout) {
            return None;
        }
        Some((path.to_owned(), control.control.value.value_type()))
    })
    .ok()
    .flatten()?;
    Some((shared, path, kind))
}

/// # Safety
/// `value` points to a readable control value.
#[no_mangle]
pub unsafe extern "C" fn acacia_input_provider_write(
    context: u64,
    device: u32,
    path: u32,
    value: *const FfiControlValue,
) -> StatusCode {
    if value.is_null() {
        return StatusCode::InvalidArgument;
    }
    let value = unsafe { &*value };
    let Some(shared) = stream(context, device) else {
        return StatusCode::InvalidHandle;
    };
    let kind = read_resource::<InputResource, _>(|input| {
        let control = input.layouts().control(name(input, path)?)?;
        let device = input
            .providers
            .devices()
            .iter()
            .find(|d| d.id.0 == device)?;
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
    let values = [
        value.value_f0,
        value.value_f1,
        value.value_f2,
        value.value_f3,
        value.value_f4,
        value.value_f5,
        value.value_f6,
    ];
    if !values.iter().all(|value| value.is_finite()) {
        return StatusCode::InvalidArgument;
    }
    let [x, y, z, a, b, c, d] = values;
    let value = match value.value_type {
        1 if x == 0.0 || x == 1.0 => ActionValue::Bool(x != 0.0),
        2 => ActionValue::Axis(x),
        3 => ActionValue::Vector2([x, y]),
        4 => ActionValue::Vector3([x, y, z]),
        5 => ActionValue::Quaternion([x, y, z, a]),
        6 => ActionValue::Pose {
            position: [x, y, z],
            rotation: [a, b, c, d],
        },
        _ => return StatusCode::InvalidArgument,
    };
    lock(&shared).events.push(RawInputEvent {
        device_id: DeviceId(device),
        control: ControlId(path - 1),
        value,
    });
    StatusCode::Ok
}

/// # Safety
/// `label` points to `label_len` UTF-8 bytes, or null for no label; `glyph`
/// is null or points to a 16-byte asset ID.
#[no_mangle]
pub unsafe extern "C" fn acacia_input_provider_display(
    context: u64,
    device: u32,
    path: u32,
    label: *const u8,
    label_len: i32,
    glyph: *const u8,
) -> StatusCode {
    let Some((shared, path, _)) = control(context, device, path) else {
        return StatusCode::InvalidArgument;
    };
    let label = if label.is_null() {
        None
    } else {
        let Some(text) = (unsafe { decode_str(label, label_len) }) else {
            return StatusCode::InvalidArgument;
        };
        Some(text)
    };
    let glyph = if glyph.is_null() {
        None
    } else {
        let bytes: [u8; 16] = unsafe { std::slice::from_raw_parts(glyph, 16) }
            .try_into()
            .expect("fixed length");
        Some(acacia_core::AssetId::from_uuid(uuid::Uuid::from_bytes(
            bytes,
        )))
    };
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
}

#[no_mangle]
pub extern "C" fn acacia_input_provider_usage(
    context: u64,
    device: u32,
    usage: u32,
    path: u32,
) -> StatusCode {
    let Some((shared, path, kind)) = control(context, device, path) else {
        return StatusCode::InvalidArgument;
    };
    let usage = read_resource::<InputResource, _>(|input| {
        let device = input
            .providers
            .devices()
            .iter()
            .find(|entry| entry.id.0 == device)?;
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
}
