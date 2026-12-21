use super::*;
// ---------------------------------------------------------------------------
// Images a script hands an element of a canvas
// ---------------------------------------------------------------------------

/// Show the render texture `texture` in the `element` of the canvas on
/// `canvas_entity`, or with a `texture` of 0 stop showing the one it was
/// handed. An element that is not a live element of the canvas, a texture that
/// is not registered or not of the default format, and an element something
/// else already shows an image in are refused with `InvalidArgument`, leaving
/// the element as it was.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ui_element_render_texture_set(
    canvas_entity: FfiEntity,
    element: FfiEntity,
    texture: u64,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        set_image(
            canvas_entity,
            bits_to_optional_entity(element.0).unwrap_or(acacia_core::Entity::PLACEHOLDER),
            true,
            (texture != 0).then_some(texture),
        )
    })
}

/// Show the runtime texture `texture` in the `element` of the canvas on
/// `canvas_entity`, or with a `texture` of 0 stop showing the one it was
/// handed. An element that is not a live element of the canvas, a texture that
/// is not registered, not Rgba8UnormSrgb or not yet applied to the GPU, and an
/// element something else already shows an image in are refused with
/// `InvalidArgument`, leaving the element as it was.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ui_element_texture_set(
    canvas_entity: FfiEntity,
    element: FfiEntity,
    texture: u64,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        set_image(
            canvas_entity,
            bits_to_optional_entity(element.0).unwrap_or(acacia_core::Entity::PLACEHOLDER),
            false,
            (texture != 0).then_some(texture),
        )
    })
}

fn set_image(
    canvas_entity: FfiEntity,
    element: acacia_core::Entity,
    is_render_texture: bool,
    texture: Option<u64>,
) -> StatusCode {
    let canvas = acacia_core::Entity::from(canvas_entity);
    let image = texture.map(|id| {
        if is_render_texture {
            acacia_ui_mount::UIElementImage::RenderTexture(id)
        } else {
            acacia_ui_mount::UIElementImage::Texture(id)
        }
    });
    if let Some(status) = with_world_mut(|world| {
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
        return status;
    }
    if let Some(result) = crate::fallback::with_dom_fallback(|fb| {
        if is_render_texture {
            fb.set_render_texture(canvas, element, texture)
        } else {
            fb.set_texture(canvas, element, texture)
        }
    }) {
        return match result {
            Ok(()) => StatusCode::Ok,
            Err(status) => status,
        };
    }
    set_last_error("no world pointer set");
    StatusCode::InternalError
}
