use super::*;
use acacia_scripting_core::abi::{ArgError, Out, slice};
use acacia_ui_api::UiElementId;
use acacia_ui_api::motion::UiPropertyError;

fn read_utf8<'a>(name: &'static str, ptr: *const u8, len: i32) -> Result<&'a str, StatusCode> {
    // SAFETY: Caller supplies `ptr` pointing to `len` readable UTF-8 bytes.
    let bytes = unsafe { slice(ptr, len) }.map_err(|err| report(name, err))?;
    std::str::from_utf8(bytes).map_err(|_| {
        set_last_error(&format!("{name} is not valid UTF-8"));
        StatusCode::InvalidArgument
    })
}

fn map_property_error(error: UiPropertyError) -> StatusCode {
    match error {
        UiPropertyError::TargetDestroyed => {
            set_last_error("UI timeline target element or canvas no longer exists");
            StatusCode::InvalidArgument
        }
        UiPropertyError::BindingInvalidated | UiPropertyError::UnsupportedProperty => {
            set_last_error("UI timeline target property is unsupported or invalid");
            StatusCode::InvalidArgument
        }
    }
}

/// Resolve an authored selector or local id on a mounted `UICanvas` to a live element handle.
///
/// # Safety
/// `selector` must point to `selector_len` readable UTF-8 bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_ui_timeline_resolve_element(
    canvas_entity: FfiEntity,
    selector: *const u8,
    selector_len: i32,
    out_element: Out<'_, FfiUiElementTarget>,
) -> StatusCode {
    if out_element.is_null() {
        return report("out_element", ArgError::Null { len: None });
    }
    let selector = match read_utf8("selector", selector, selector_len) {
        Ok(text) => text,
        Err(status) => return status,
    };
    match with_world(|world| {
        let canvas = acacia_core::Entity::from(canvas_entity);
        if let Err(status) = require_canvas(world, canvas) {
            return status;
        }
        let Some(element) = acacia_ui_mount::motion::resolve_element_selector(world, canvas, selector) else {
            set_last_error("UI timeline element selector matched no mounted element");
            return StatusCode::InvalidArgument;
        };
        out_element.write(FfiUiElementTarget {
            slot: element.slot,
            generation: element.generation,
        });
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Acquire or release timeline override priority for `(canvas, element, property)`.
///
/// # Safety
/// `property` must point to `property_len` readable UTF-8 bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_ui_timeline_override_set(
    canvas_entity: FfiEntity,
    element_slot: u64,
    element_generation: u32,
    property: *const u8,
    property_len: i32,
    active: acacia_scripting_core::FfiBool,
) -> StatusCode {
    let property = match read_utf8("property", property, property_len) {
        Ok(text) => text,
        Err(status) => return status,
    };
    let Some(target) = acacia_ui_mount::motion::resolve_anim_target(property) else {
        set_last_error("unknown or non-animatable UI timeline property");
        return StatusCode::InvalidArgument;
    };
    let element = UiElementId::new(element_slot, element_generation);
    match with_world_mut(|world| {
        let canvas = acacia_core::Entity::from(canvas_entity);
        if let Err(status) = require_canvas(world, canvas) {
            return status;
        }
        acacia_ui_mount::motion::set_timeline_override(world, canvas, element, &target, bool::from(active));
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Write a sampled timeline value into the unified `Timeline` UI property layer.
///
/// # Safety
/// `property` must point to `property_len` readable UTF-8 bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_ui_timeline_value_set(
    canvas_entity: FfiEntity,
    element_slot: u64,
    element_generation: u32,
    property: *const u8,
    property_len: i32,
    value_kind: u8,
    x: f32,
    y: f32,
    z: f32,
    w: f32,
) -> StatusCode {
    let property = match read_utf8("property", property, property_len) {
        Ok(text) => text,
        Err(status) => return status,
    };
    let Some(target) = acacia_ui_mount::motion::resolve_anim_target(property) else {
        set_last_error("unknown or non-animatable UI timeline property");
        return StatusCode::InvalidArgument;
    };
    let element = UiElementId::new(element_slot, element_generation);
    match with_world_mut(|world| {
        let canvas = acacia_core::Entity::from(canvas_entity);
        if let Err(status) = require_canvas(world, canvas) {
            return status;
        }
        acacia_ui_mount::motion::write_timeline_layer_components(
            world,
            canvas,
            element,
            &target,
            value_kind,
            [x, y, z, w],
        )
        .map_or_else(map_property_error, |()| StatusCode::Ok)
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}
