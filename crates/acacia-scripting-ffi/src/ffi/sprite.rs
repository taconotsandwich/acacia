//! FFI exports for `Sprite` and `TextureAtlas` asset wrappers.
//!
//! Mirrors the layout used by `audio_clip`/`texture_asset` exports in
//! [`asset`](super::asset). A loaded [`Sprite`] is queried for its parent
//! atlas ID; a loaded [`TextureAtlas`] exposes per-sprite name lookup and
//! its underlying image handle so C# scripts can resolve named frames at
//! runtime.

use acacia_render2d::sprite_asset::{Sprite, TextureAtlas};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::StatusCode;

use acacia_scripting_core::assets::loaded_asset;

unsafe fn copy_utf8(text: &str, out_ptr: *mut u8, out_len: i32) -> i32 {
    if out_len < 0 {
        set_last_error("invalid output buffer length");
        return -1;
    }

    let bytes = text.as_bytes();
    if out_ptr.is_null() || out_len == 0 {
        return bytes.len() as i32;
    }

    let copy_len = bytes.len().min(out_len as usize);
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_ptr, copy_len);
    }
    bytes.len() as i32
}

unsafe fn copy_uuid_bytes(uuid_bytes: &[u8; 16], out_ptr: *mut u8) {
    unsafe {
        std::ptr::copy_nonoverlapping(uuid_bytes.as_ptr(), out_ptr, 16);
    }
}

// ---------------------------------------------------------------------------
// TextureAtlas
// ---------------------------------------------------------------------------

/// Number of sprite entries packed in a loaded `TextureAtlas`.
///
/// Returns `-1` and sets the FFI last-error if `handle` does not resolve to a
/// loaded `TextureAtlas`.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_texture_atlas_sprite_count(handle: u64) -> i32 {
    loaded_asset::<TextureAtlas>(handle)
        .map(|atlas| atlas.sprites.len() as i32)
        .unwrap_or_else(|| {
            set_last_error("handle is not a loaded TextureAtlas");
            -1
        })
}

/// Copy the name of the sprite at `index` into the UTF-8 output buffer.
///
/// Returns the required byte length, or `-1` on error (invalid handle, out of
/// range index, etc.). Following the existing copy_utf8 convention, callers
/// should call once with a null `out_ptr` to size the buffer and then again
/// with a writable buffer.
///
/// # Safety
///
/// When non-null, `out_ptr` must point to at least `out_len` writable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_texture_atlas_sprite_name_at(
    handle: u64,
    index: i32,
    out_ptr: *mut u8,
    out_len: i32,
) -> i32 {
    let Some(atlas) = loaded_asset::<TextureAtlas>(handle) else {
        set_last_error("handle is not a loaded TextureAtlas");
        return -1;
    };
    if index < 0 {
        set_last_error("sprite index is negative");
        return -1;
    }
    let Some(entry) = atlas.sprites.get(index as usize) else {
        set_last_error("sprite index is out of range");
        return -1;
    };
    unsafe { copy_utf8(&entry.name, out_ptr, out_len) }
}

/// Copy the `sprite_id` of the entry at `index` as a 16-byte big-endian UUID.
///
/// # Safety
///
/// `out_asset_id_ptr` must point to at least 16 writable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_texture_atlas_sprite_id_at(
    handle: u64,
    index: i32,
    out_asset_id_ptr: *mut u8,
) -> StatusCode {
    if out_asset_id_ptr.is_null() {
        set_last_error("null sprite id output");
        return StatusCode::InvalidArgument;
    }
    let Some(atlas) = loaded_asset::<TextureAtlas>(handle) else {
        set_last_error("handle is not a loaded TextureAtlas");
        return StatusCode::InvalidArgument;
    };
    if index < 0 {
        set_last_error("sprite index is negative");
        return StatusCode::InvalidArgument;
    }
    let Some(entry) = atlas.sprites.get(index as usize) else {
        set_last_error("sprite index is out of range");
        return StatusCode::InvalidArgument;
    };
    unsafe { copy_uuid_bytes(entry.sprite_id.uuid().as_bytes(), out_asset_id_ptr) };
    StatusCode::Ok
}

/// Copy the `sprite_id` of the entry whose name matches `name_ptr` as a
/// 16-byte big-endian UUID. Returns [`StatusCode::InvalidArgument`] when no
/// entry with that name exists.
///
/// # Safety
///
/// `name_ptr` must point to valid UTF-8 bytes of length `name_len`.
/// `out_asset_id_ptr` must point to at least 16 writable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_texture_atlas_sprite_id_for_name(
    handle: u64,
    name_ptr: *const u8,
    name_len: i32,
    out_asset_id_ptr: *mut u8,
) -> StatusCode {
    if name_ptr.is_null() || name_len < 0 || out_asset_id_ptr.is_null() {
        set_last_error("invalid arguments");
        return StatusCode::InvalidArgument;
    }
    let Some(atlas) = loaded_asset::<TextureAtlas>(handle) else {
        set_last_error("handle is not a loaded TextureAtlas");
        return StatusCode::InvalidArgument;
    };

    let name_bytes = unsafe { std::slice::from_raw_parts(name_ptr, name_len as usize) };
    let name = match std::str::from_utf8(name_bytes) {
        Ok(s) => s,
        Err(_) => {
            set_last_error("sprite name is not valid UTF-8");
            return StatusCode::InvalidArgument;
        }
    };
    if name.trim().is_empty() {
        set_last_error("sprite name cannot be empty");
        return StatusCode::InvalidArgument;
    }

    let Some(entry) = atlas.sprite(name) else {
        set_last_error("no sprite with that name in the atlas");
        return StatusCode::InvalidArgument;
    };
    unsafe { copy_uuid_bytes(entry.sprite_id.uuid().as_bytes(), out_asset_id_ptr) };
    StatusCode::Ok
}

/// Copy the underlying image asset id of a loaded `TextureAtlas` into a
/// 16-byte big-endian UUID buffer. Returns [`StatusCode::InvalidArgument`]
/// when the atlas has no `texture` (e.g. a renderer test that uploaded
/// directly).
///
/// # Safety
///
/// `out_asset_id_ptr` must point to at least 16 writable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_texture_atlas_image_id(
    handle: u64,
    out_asset_id_ptr: *mut u8,
) -> StatusCode {
    if out_asset_id_ptr.is_null() {
        set_last_error("null image id output");
        return StatusCode::InvalidArgument;
    }
    let Some(atlas) = loaded_asset::<TextureAtlas>(handle) else {
        set_last_error("handle is not a loaded TextureAtlas");
        return StatusCode::InvalidArgument;
    };
    let Some(image) = atlas.texture.as_ref() else {
        set_last_error("texture atlas has no image handle");
        return StatusCode::ComponentNotFound;
    };
    unsafe { copy_uuid_bytes(image.id().uuid().as_bytes(), out_asset_id_ptr) };
    StatusCode::Ok
}

// ---------------------------------------------------------------------------
// Sprite
// ---------------------------------------------------------------------------

/// Copy the parent atlas asset id of a loaded `Sprite` into a 16-byte
/// big-endian UUID buffer.
///
/// # Safety
///
/// `out_asset_id_ptr` must point to at least 16 writable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_render2d_atlas_id(
    handle: u64,
    out_asset_id_ptr: *mut u8,
) -> StatusCode {
    if out_asset_id_ptr.is_null() {
        set_last_error("null atlas id output");
        return StatusCode::InvalidArgument;
    }
    let Some(sprite) = loaded_asset::<Sprite>(handle) else {
        set_last_error("handle is not a loaded Sprite");
        return StatusCode::InvalidArgument;
    };
    unsafe { copy_uuid_bytes(sprite.atlas.id().uuid().as_bytes(), out_asset_id_ptr) };
    StatusCode::Ok
}

/// Pixels-per-unit baked into a loaded `Sprite`. Returns a negative value and
/// sets the FFI last-error when the handle is invalid.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_render2d_pixels_per_unit(handle: u64) -> f32 {
    match loaded_asset::<Sprite>(handle) {
        Some(sprite) if sprite.pixels_per_unit.is_finite() && sprite.pixels_per_unit > 0.0 => {
            sprite.pixels_per_unit
        }
        Some(_) => {
            set_last_error("sprite pixels_per_unit must be finite and positive");
            -1.0
        }
        None => {
            set_last_error("handle is not a loaded Sprite");
            -1.0
        }
    }
}
