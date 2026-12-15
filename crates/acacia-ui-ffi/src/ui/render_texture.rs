use super::*;
// ---------------------------------------------------------------------------
// Images a script hands an element of a canvas
// ---------------------------------------------------------------------------

/// Show the render texture `texture` in the element of the canvas on
/// `canvas_entity` that `element_slot` and `element_generation` name, or with
/// a `texture` of 0 stop showing the one it was handed. An element that is
/// not a live element of the canvas, a texture that is not registered or not
/// of the default format, and an element something else already shows an
/// image in are refused with `InvalidArgument`, leaving the element as it was.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ui_element_render_texture_set(
    canvas_entity: FfiEntity,
    element_slot: u64,
    element_generation: u32,
    texture: u64,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        set_image(
            canvas_entity,
            acacia_ui_api::UiElementId::new(element_slot, element_generation),
            (texture != 0).then_some(acacia_ui_mount::UiElementImage::RenderTexture(texture)),
        )
    })
}

/// Show the runtime texture `texture` in the element of the canvas on
/// `canvas_entity` that `element_slot` and `element_generation` name, or with
/// a `texture` of 0 stop showing the one it was handed. An element that is
/// not a live element of the canvas, a texture that is not registered, not
/// RGBA8Srgb or not yet applied to the GPU, and an element something else
/// already shows an image in are refused with `InvalidArgument`, leaving the
/// element as it was.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ui_element_texture_set(
    canvas_entity: FfiEntity,
    element_slot: u64,
    element_generation: u32,
    texture: u64,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        set_image(
            canvas_entity,
            acacia_ui_api::UiElementId::new(element_slot, element_generation),
            (texture != 0).then_some(acacia_ui_mount::UiElementImage::Texture(texture)),
        )
    })
}

fn set_image(
    canvas_entity: FfiEntity,
    element: acacia_ui_api::UiElementId,
    image: Option<acacia_ui_mount::UiElementImage>,
) -> StatusCode {
    match with_world_mut(|world| {
        let canvas = acacia_core::Entity::from(canvas_entity);
        if let Err(status) = require_canvas(world, canvas) {
            return status;
        }
        match acacia_ui_mount::set_element_image(world, canvas, element, image) {
            Ok(()) => StatusCode::Ok,
            Err(refusal) => {
                set_last_error(&refusal.to_string());
                StatusCode::InvalidArgument
            }
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}
