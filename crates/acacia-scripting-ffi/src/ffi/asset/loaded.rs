#[cfg(feature = "acacia-animation3d")]
use acacia_animation3d::AnimationClip3D;
#[cfg(feature = "acacia-audio")]
use acacia_audio::{AudioClip, AudioClipLoadType};
#[cfg(feature = "acacia-rendering")]
use acacia_image::Texture;
#[cfg(feature = "acacia-rendering3d")]
use acacia_material::{DiffusionProfile, LitMaterial, PbrMaterial, UnlitMaterial};
#[cfg(feature = "acacia-rendering3d")]
use acacia_mesh::Mesh;
#[cfg(feature = "acacia-rendering3d")]
use acacia_scripting_core::StatusCode;
#[cfg(feature = "acacia-rendering3d")]
use acacia_scripting_core::abi::{ArgError, Out};
use acacia_scripting_core::abi::{copy_truncating, query_out_slice};
#[cfg(any(
    feature = "acacia-animation3d",
    feature = "acacia-audio",
    feature = "acacia-rendering",
    feature = "acacia-rendering3d",
))]
use acacia_scripting_core::assets::loaded_asset;
use acacia_scripting_core::assets::{binary_asset, binary_asset_len, text_asset};
#[cfg(any(
    feature = "acacia-animation3d",
    feature = "acacia-audio",
    feature = "acacia-rendering",
    feature = "acacia-rendering3d",
))]
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::report;

use super::asset_failed;

/// Get the byte length of a loaded `BinaryAsset`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_binary_asset_len(handle: u64) -> i32 {
    match binary_asset_len(handle) {
        Ok(len) => len as i32,
        Err(error) => {
            asset_failed(error.into());
            -1
        }
    }
}

/// Copy loaded `BinaryAsset` bytes.
///
/// Returns the required byte length, or -1 if the handle is not a loaded
/// BinaryAsset.
///
/// # Safety
///
/// `out_ptr` is null or points to `out_len` writable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_binary_asset_bytes(
    handle: u64,
    out_ptr: *mut u8,
    out_len: i32,
) -> i32 {
    // SAFETY: C# passes `out_ptr` as `out_len` writable bytes, or null to query the length.
    let out = match unsafe { query_out_slice(out_ptr, out_len) } {
        Ok(out) => out,
        Err(err) => {
            report("out_ptr", err);
            return -1;
        }
    };

    let asset = match binary_asset(handle) {
        Ok(asset) => asset,
        Err(error) => {
            asset_failed(error.into());
            return -1;
        }
    };

    copy_truncating(out, asset.bytes.as_slice()).required as i32
}

/// Copy loaded `TextAsset` UTF-8 text.
///
/// # Safety
///
/// `out_ptr` is null or points to `out_len` writable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_text_asset_text(
    handle: u64,
    out_ptr: *mut u8,
    out_len: i32,
) -> i32 {
    let asset = match text_asset(handle) {
        Ok(asset) => asset,
        Err(error) => {
            asset_failed(error.into());
            return -1;
        }
    };

    // SAFETY: C# passes `out_ptr` as `out_len` writable bytes, or null to query the length.
    let out = match unsafe { query_out_slice(out_ptr, out_len) } {
        Ok(out) => out,
        Err(err) => {
            report("out_ptr", err);
            return -1;
        }
    };
    copy_truncating(out, asset.text.as_bytes()).required as i32
}

/// Width of a loaded `TextureAsset`.
#[cfg(feature = "acacia-rendering")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_texture_asset_width(handle: u64) -> i32 {
    loaded_asset::<Texture>(handle)
        .map(|asset| asset.width as i32)
        .unwrap_or_else(|| {
            set_last_error("handle is not a loaded TextureAsset");
            -1
        })
}

/// Height of a loaded `TextureAsset`.
#[cfg(feature = "acacia-rendering")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_texture_asset_height(handle: u64) -> i32 {
    loaded_asset::<Texture>(handle)
        .map(|asset| asset.height as i32)
        .unwrap_or_else(|| {
            set_last_error("handle is not a loaded TextureAsset");
            -1
        })
}

/// Format of a loaded `TextureAsset`: 0=Rgba8, 1=Bc7, 2=Astc4x4, 3=Etc2.
#[cfg(feature = "acacia-rendering")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_texture_asset_format(handle: u64) -> i32 {
    loaded_asset::<Texture>(handle)
        .map(|asset| match asset.format {
            acacia_image::ImageFormat::Rgba8 => 0,
            acacia_image::ImageFormat::Bc7 => 1,
            acacia_image::ImageFormat::Astc4x4 => 2,
            acacia_image::ImageFormat::Etc2 => 3,
        })
        .unwrap_or_else(|| {
            set_last_error("handle is not a loaded TextureAsset");
            -1
        })
}

/// Mip count of a loaded `TextureAsset`.
#[cfg(feature = "acacia-rendering")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_texture_asset_mip_count(handle: u64) -> i32 {
    loaded_asset::<Texture>(handle)
        .map(|asset| asset.mip_count() as i32)
        .unwrap_or_else(|| {
            set_last_error("handle is not a loaded TextureAsset");
            -1
        })
}

/// Vertex count of a loaded `MeshAsset`.
#[cfg(feature = "acacia-rendering3d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_mesh_asset_vertex_count(handle: u64) -> i32 {
    loaded_asset::<Mesh>(handle)
        .map(|asset| asset.vertex_count() as i32)
        .unwrap_or_else(|| {
            set_last_error("handle is not a loaded MeshAsset");
            -1
        })
}

/// Index count of a loaded `MeshAsset`.
#[cfg(feature = "acacia-rendering3d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_mesh_asset_index_count(handle: u64) -> i32 {
    loaded_asset::<Mesh>(handle)
        .map(|asset| asset.index_count() as i32)
        .unwrap_or_else(|| {
            set_last_error("handle is not a loaded MeshAsset");
            -1
        })
}

/// Copy loaded `MeshAsset` bounds as min xyz followed by max xyz.
#[cfg(feature = "acacia-rendering3d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_mesh_asset_bounds(handle: u64, out_ptr: Out<'_, [f32; 6]>) -> StatusCode {
    if out_ptr.is_null() {
        return report("out_ptr", ArgError::Null { len: None });
    }
    let Some(asset) = loaded_asset::<Mesh>(handle) else {
        set_last_error("handle is not a loaded MeshAsset");
        return StatusCode::InvalidArgument;
    };

    let values = [
        asset.bounds.min[0],
        asset.bounds.min[1],
        asset.bounds.min[2],
        asset.bounds.max[0],
        asset.bounds.max[1],
        asset.bounds.max[2],
    ];
    out_ptr.write(values);
    StatusCode::Ok
}

#[cfg(feature = "acacia-audio")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_clip_duration(handle: u64) -> f64 {
    loaded_asset::<AudioClip>(handle)
        .map(|asset| asset.duration)
        .unwrap_or_else(|| {
            set_last_error("handle is not a loaded AudioClipAsset");
            -1.0
        })
}

#[cfg(feature = "acacia-audio")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_clip_channels(handle: u64) -> i32 {
    loaded_asset::<AudioClip>(handle)
        .map(|asset| asset.channels as i32)
        .unwrap_or_else(|| {
            set_last_error("handle is not a loaded AudioClipAsset");
            -1
        })
}

#[cfg(feature = "acacia-audio")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_clip_sample_rate(handle: u64) -> i32 {
    loaded_asset::<AudioClip>(handle)
        .map(|asset| asset.sample_rate as i32)
        .unwrap_or_else(|| {
            set_last_error("handle is not a loaded AudioClipAsset");
            -1
        })
}

#[cfg(feature = "acacia-audio")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_clip_load_type(handle: u64) -> i32 {
    loaded_asset::<AudioClip>(handle)
        .map(|asset| match asset.load_type {
            AudioClipLoadType::Buffer => 0,
            AudioClipLoadType::Streaming => 1,
        })
        .unwrap_or_else(|| {
            set_last_error("handle is not a loaded AudioClipAsset");
            -1
        })
}

/// Copy loaded material base color as rgba floats.
#[cfg(feature = "acacia-rendering3d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_material_asset_base_color(
    handle: u64,
    out_ptr: Out<'_, [f32; 4]>,
) -> StatusCode {
    if out_ptr.is_null() {
        return report("out_ptr", ArgError::Null { len: None });
    }

    let color = match loaded_asset::<UnlitMaterial>(handle) {
        Some(asset) => asset.base_color,
        _ => match loaded_asset::<LitMaterial>(handle) {
            Some(asset) => asset.base_color,
            _ => match loaded_asset::<PbrMaterial>(handle) {
                Some(asset) => asset.base_color,
                _ => {
                    set_last_error("handle is not a loaded MaterialAsset");
                    return StatusCode::InvalidArgument;
                }
            },
        },
    };

    out_ptr.write(color);
    StatusCode::Ok
}

#[cfg(feature = "acacia-rendering3d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_material_asset_metallic(handle: u64) -> f32 {
    match loaded_asset::<PbrMaterial>(handle) {
        Some(asset) => asset.metallic,
        _ => {
            if loaded_asset::<UnlitMaterial>(handle).is_some()
                || loaded_asset::<LitMaterial>(handle).is_some()
            {
                0.0
            } else {
                set_last_error("handle is not a loaded MaterialAsset");
                -1.0
            }
        }
    }
}

#[cfg(feature = "acacia-rendering3d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_material_asset_roughness(handle: u64) -> f32 {
    match loaded_asset::<PbrMaterial>(handle) {
        Some(asset) => asset.roughness,
        _ => {
            if loaded_asset::<UnlitMaterial>(handle).is_some()
                || loaded_asset::<LitMaterial>(handle).is_some()
            {
                0.0
            } else {
                set_last_error("handle is not a loaded MaterialAsset");
                -1.0
            }
        }
    }
}

/// Copy a loaded `DiffusionProfileAsset` as ten f32 values: the scatter
/// color's red, green and blue, the scatter distance, the transmission
/// tint's red, green and blue, the index of refraction, then the thickness
/// range's min and max.
#[cfg(feature = "acacia-rendering3d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_material_diffusion_profile_values(
    handle: u64,
    out_ptr: Out<'_, [f32; 10]>,
) -> StatusCode {
    if out_ptr.is_null() {
        return report("out_ptr", ArgError::Null { len: None });
    }
    let Some(profile) = loaded_asset::<DiffusionProfile>(handle) else {
        set_last_error("handle is not a loaded DiffusionProfileAsset");
        return StatusCode::InvalidArgument;
    };

    let values = [
        profile.scatter_color.x,
        profile.scatter_color.y,
        profile.scatter_color.z,
        profile.scatter_distance,
        profile.transmission_tint.x,
        profile.transmission_tint.y,
        profile.transmission_tint.z,
        profile.ior,
        profile.thickness_range.x,
        profile.thickness_range.y,
    ];
    out_ptr.write(values);
    StatusCode::Ok
}

#[cfg(feature = "acacia-animation3d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animation_clip_duration(handle: u64) -> f32 {
    loaded_asset::<AnimationClip3D>(handle)
        .map(|asset| asset.duration)
        .unwrap_or_else(|| {
            set_last_error("handle is not a loaded AnimationClip3D");
            -1.0
        })
}

#[cfg(feature = "acacia-animation3d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animation_clip_sample_rate(handle: u64) -> f32 {
    loaded_asset::<AnimationClip3D>(handle)
        .map(|asset| asset.sample_rate)
        .unwrap_or_else(|| {
            set_last_error("handle is not a loaded AnimationClip3D");
            -1.0
        })
}

#[cfg(feature = "acacia-animation3d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animation_clip_track_count(handle: u64) -> i32 {
    loaded_asset::<AnimationClip3D>(handle)
        .map(|asset| asset.tracks.track_count() as i32)
        .unwrap_or_else(|| {
            set_last_error("handle is not a loaded AnimationClip3D");
            -1
        })
}
