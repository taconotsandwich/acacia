//! FFI exports for `Sprite` and `TextureAtlas` asset wrappers.
//!
//! Mirrors the layout used by `audio_clip`/`texture_asset` exports in
//! [`asset`](super::asset). A loaded [`Sprite`] is queried for its parent
//! atlas ID; a loaded [`TextureAtlas`] exposes per-sprite name lookup and
//! its underlying image handle so C# scripts can resolve named frames at
//! runtime.

use acacia_ffi_abi::{ArgError, IdOut, copy_truncating, query_out_slice, utf8};
use acacia_render2d::sprite_asset::{Sprite, TextureAtlas};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::report;

use acacia_scripting_core::assets::loaded_asset;

// ---------------------------------------------------------------------------
// TextureAtlas
// ---------------------------------------------------------------------------

/// Number of sprite entries packed in a loaded `TextureAtlas`.
///
/// Returns `-1` and sets the FFI last-error if `handle` does not resolve to a
/// loaded `TextureAtlas`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_texture_atlas_sprite_count(handle: u64) -> i32 {
    acacia_ffi_abi::guard(|| {
        loaded_asset::<TextureAtlas>(handle)
            .map(|atlas| acacia_render2d::engine::atlas_sprites(&atlas).len() as i32)
            .unwrap_or_else(|| {
                set_last_error("handle is not a loaded TextureAtlas");
                -1
            })
    })
}

/// Copy the name of the sprite at `index` into the UTF-8 output buffer.
///
/// Returns the required byte length, or `-1` on error (invalid handle, out of
/// range index, etc.). Callers should call once with a null `out_ptr` to size
/// the buffer and then again with a writable buffer.
///
/// # Safety
///
/// `out_ptr` points to `out_len` writable bytes, or is null for a sizing request.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_texture_atlas_sprite_name_at(
    handle: u64,
    index: i32,
    out_ptr: *mut u8,
    out_len: i32,
) -> i32 {
    acacia_ffi_abi::guard(|| {
        let Some(atlas) = loaded_asset::<TextureAtlas>(handle) else {
            set_last_error("handle is not a loaded TextureAtlas");
            return -1;
        };
        if index < 0 {
            set_last_error("sprite index is negative");
            return -1;
        }
        let Some(entry) = acacia_render2d::engine::atlas_sprites(&atlas).get(index as usize) else {
            set_last_error("sprite index is out of range");
            return -1;
        };
        // SAFETY: C# passes `out_ptr` as `out_len` writable bytes, or null to query the length.
        match unsafe { query_out_slice(out_ptr, out_len) } {
            Ok(out) => copy_truncating(out, entry.name.as_bytes()).required as i32,
            Err(err) => {
                report("out_ptr", err);
                -1
            }
        }
    })
}

/// Copy the `sprite_id` of the entry at `index` as a 16-byte big-endian UUID.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_texture_atlas_sprite_id_at(
    handle: u64,
    index: i32,
    out_asset_id_ptr: IdOut<'_>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_asset_id_ptr.is_null() {
            return report("out_asset_id_ptr", ArgError::Null { len: None });
        }
        let Some(atlas) = loaded_asset::<TextureAtlas>(handle) else {
            set_last_error("handle is not a loaded TextureAtlas");
            return StatusCode::InvalidArgument;
        };
        if index < 0 {
            set_last_error("sprite index is negative");
            return StatusCode::InvalidArgument;
        }
        let Some(entry) = acacia_render2d::engine::atlas_sprites(&atlas).get(index as usize) else {
            set_last_error("sprite index is out of range");
            return StatusCode::InvalidArgument;
        };
        out_asset_id_ptr.write(*entry.sprite_id.value().as_bytes());
        StatusCode::Ok
    })
}

/// Copy the `sprite_id` of the entry whose name matches `name_ptr` as a
/// 16-byte big-endian UUID. Returns [`StatusCode::InvalidArgument`] when no
/// entry with that name exists.
///
/// # Safety
///
/// `name_ptr` points to `name_len` readable bytes, or `name_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_texture_atlas_sprite_id_for_name(
    handle: u64,
    name_ptr: *const u8,
    name_len: i32,
    out_asset_id_ptr: IdOut<'_>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `name_ptr` as `name_len` readable bytes.
        let name = match unsafe { utf8(name_ptr, name_len) } {
            Ok(name) => name,
            Err(err) => return report("name_ptr", err),
        };
        if out_asset_id_ptr.is_null() {
            return report("out_asset_id_ptr", ArgError::Null { len: None });
        }
        let Some(atlas) = loaded_asset::<TextureAtlas>(handle) else {
            set_last_error("handle is not a loaded TextureAtlas");
            return StatusCode::InvalidArgument;
        };

        if name.trim().is_empty() {
            set_last_error("sprite name cannot be empty");
            return StatusCode::InvalidArgument;
        }

        let Some(entry) = acacia_render2d::engine::atlas_sprite(&atlas, name) else {
            set_last_error("no sprite with that name in the atlas");
            return StatusCode::InvalidArgument;
        };
        out_asset_id_ptr.write(*entry.sprite_id.value().as_bytes());
        StatusCode::Ok
    })
}

/// Copy the underlying image asset id of a loaded `TextureAtlas` into a
/// 16-byte big-endian UUID buffer. Returns [`StatusCode::InvalidArgument`]
/// when the atlas has no `texture` (e.g. a renderer test that uploaded
/// directly).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_texture_atlas_image_id(handle: u64, out_asset_id_ptr: IdOut<'_>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_asset_id_ptr.is_null() {
            return report("out_asset_id_ptr", ArgError::Null { len: None });
        }
        let Some(atlas) = loaded_asset::<TextureAtlas>(handle) else {
            set_last_error("handle is not a loaded TextureAtlas");
            return StatusCode::InvalidArgument;
        };
        let Some(image) = acacia_render2d::engine::atlas_texture(&atlas) else {
            set_last_error("texture atlas has no image handle");
            return StatusCode::ComponentNotFound;
        };
        out_asset_id_ptr.write(*image.id().value().as_bytes());
        StatusCode::Ok
    })
}

// ---------------------------------------------------------------------------
// Sprite
// ---------------------------------------------------------------------------

/// Copy the parent atlas asset id of a loaded `Sprite` into a 16-byte
/// big-endian UUID buffer.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sprite_atlas_id(handle: u64, out_asset_id_ptr: IdOut<'_>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_asset_id_ptr.is_null() {
            return report("out_asset_id_ptr", ArgError::Null { len: None });
        }
        let Some(sprite) = loaded_asset::<Sprite>(handle) else {
            set_last_error("handle is not a loaded Sprite");
            return StatusCode::InvalidArgument;
        };
        out_asset_id_ptr.write(*sprite.atlas().id().value().as_bytes());
        StatusCode::Ok
    })
}

/// Pixels-per-unit baked into a loaded `Sprite`. Returns a negative value and
/// sets the FFI last-error when the handle is invalid.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sprite_pixels_per_unit(handle: u64) -> f32 {
    acacia_ffi_abi::guard(|| match loaded_asset::<Sprite>(handle) {
        Some(sprite) if sprite.pixels_per_unit().is_finite() && sprite.pixels_per_unit() > 0.0 => {
            sprite.pixels_per_unit()
        }
        Some(_) => {
            set_last_error("sprite pixels_per_unit must be finite and positive");
            -1.0
        }
        None => {
            set_last_error("handle is not a loaded Sprite");
            -1.0
        }
    })
}
