use super::*;
use crate::fallback::with_dom_fallback;
use crate::ffi_types::FfiUIImage;
use crate::helpers::{no_world_status, require_out, resolve_canvas_arg, resolve_canvas_in_world};
use acacia_core::engine::EntityBits;
use acacia_core::engine::{asset_id_as_bytes, asset_id_from_bytes};
use acacia_core::{AssetId, Entity, TextureRef};
use acacia_scripting_core::conversions::texture_ref;
use acacia_scripting_core::ffi::validation::invalid_arg;
use acacia_ui_mount::{UIImage, UIImageParts, element_image, set_element_image, ui_image_from_parts, ui_image_parts};

// ---------------------------------------------------------------------------
// Images a script hands an element of a canvas
// ---------------------------------------------------------------------------

/// Show `image` in the `element` of the canvas on `canvas_entity`, or with the
/// empty image stop showing the one it was handed. A `canvas_entity` of 0 is
/// the canvas that holds the element.
///
/// Bytes no script makes, a sprite and a texture both set among them, are
/// refused with `InvalidArgument`, and a sprite where the 2D rendering package
/// is not built with `Unsupported`. An element that is not a live element of
/// the canvas, and one something else already shows an image in, are refused
/// with `InvalidArgument`, leaving the element as it was. Whether the texture
/// or sprite exists is checked where it is drawn.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ui_element_image_set(
    canvas_entity: FfiEntity,
    element: FfiEntity,
    image: In<'_, FfiUIImage>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let image = match ui_image("image", image) {
            Ok(image) => image,
            Err(status) => return status,
        };
        let element = bits_to_optional_entity(element.0).unwrap_or(Entity::PLACEHOLDER);
        let result = with_world_mut(|world| {
            let canvas = resolve_canvas_in_world(world, canvas_entity, element)?;
            require_canvas(world, canvas)?;
            set_element_image(world, canvas, element, image).map_err(|refusal| {
                set_last_error(&refusal.to_string());
                StatusCode::InvalidArgument
            })
        })
        .or_else(|| with_dom_fallback(|fb| fb.set_image(resolve_canvas_arg(canvas_entity), element, image)));
        match result {
            Some(Ok(())) => StatusCode::Ok,
            Some(Err(status)) => status,
            None => no_world_status(),
        }
    })
}

/// Write the image the `element` of the canvas on `canvas_entity` was handed
/// and still shows, else the empty image, to `out_image`. A `canvas_entity`
/// of 0 is the canvas that holds the element.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ui_element_image_get(
    canvas_entity: FfiEntity,
    element: FfiEntity,
    out_image: Out<'_, FfiUIImage>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_image", &out_image) {
            return status;
        }
        let element = bits_to_optional_entity(element.0).unwrap_or(Entity::PLACEHOLDER);
        let Some(result) = with_world(|world| {
            let canvas = resolve_canvas_in_world(world, canvas_entity, element)?;
            require_canvas(world, canvas)?;
            Ok(element_image(world, canvas, element))
        }) else {
            return no_world_status();
        };
        match result {
            Ok(image) => {
                out_image.write(ffi_image(image));
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

/// Decode the image a script passed as `arg`: a sprite's id, or the texture
/// [`texture_ref`] decodes, never both.
fn ui_image(arg: &'static str, value: In<'_, FfiUIImage>) -> Result<UIImage, StatusCode> {
    let value = required(value).map_err(|err| report(arg, err))?;
    let texture = texture_ref(arg, Some(&value.texture))?;
    let sprite = asset_id_from_bytes(value.sprite);
    if sprite == AssetId::NIL {
        return Ok(UIImage::from(texture));
    }
    if !texture.is_nil() {
        return invalid_arg(&format!("{arg}: an image is a sprite or a texture, not both"));
    }
    ui_image_from_parts(UIImageParts::Sprite(sprite)).ok_or_else(|| {
        set_last_error(&format!("{arg}: a sprite needs the 2D rendering package"));
        StatusCode::Unsupported
    })
}

/// The bytes a script reads `image` from.
fn ffi_image(image: UIImage) -> FfiUIImage {
    let (sprite, texture) = match ui_image_parts(image) {
        UIImageParts::Texture(texture) => (AssetId::NIL, texture),
        UIImageParts::Sprite(id) => (id, TextureRef::nil()),
    };
    FfiUIImage {
        sprite: *asset_id_as_bytes(&sprite),
        texture: texture.into(),
    }
}
