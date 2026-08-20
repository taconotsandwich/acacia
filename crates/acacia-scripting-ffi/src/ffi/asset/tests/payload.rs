#[cfg(feature = "acacia-audio")]
use std::sync::Arc;

#[cfg(feature = "acacia-audio")]
use super::support::make_loaded_audio_clip_handle;
#[cfg(feature = "acacia-rendering")]
use super::support::make_loaded_image_handle;
use super::support::make_loaded_text_handle;
#[cfg(feature = "acacia-audio")]
use crate::ffi::asset::acacia_audio_clip_load_type;
use crate::ffi::asset::{acacia_binary_asset_bytes, acacia_handle_release, acacia_text_asset_text};
#[cfg(feature = "acacia-rendering3d")]
use crate::ffi::asset::{acacia_material_asset_metallic, acacia_material_asset_roughness};
#[cfg(feature = "acacia-rendering")]
use crate::ffi::asset::{
    acacia_texture_asset_format, acacia_texture_asset_height, acacia_texture_asset_mip_count,
    acacia_texture_asset_width,
};
#[cfg(feature = "acacia-rendering")]
use acacia_scripting_core::StatusCode;

#[test]
fn binary_asset_bytes_negative_len_returns_negative() {
    let mut buffer = [0u8; 16];
    let len = unsafe { acacia_binary_asset_bytes(99999, buffer.as_mut_ptr(), -1) };
    assert_eq!(len, -1);
}

/// The two-call protocol: ask with no buffer to learn the length, then ask
/// again with one that size. Both calls answer the full length; only the second
/// writes.
#[test]
fn text_asset_text_reports_length_before_it_copies() {
    let handle = make_loaded_text_handle("story");

    let needed = unsafe { acacia_text_asset_text(handle, std::ptr::null_mut(), 0) };
    assert_eq!(needed, "story".len() as i32);

    let mut buffer = vec![0u8; needed as usize];
    let written = unsafe { acacia_text_asset_text(handle, buffer.as_mut_ptr(), needed) };
    assert_eq!(written, needed);
    assert_eq!(std::str::from_utf8(&buffer).unwrap(), "story");

    // A buffer shorter than the text still reports the full length and copies
    // only what fits.
    let mut short = [0u8; 2];
    let written = unsafe { acacia_text_asset_text(handle, short.as_mut_ptr(), 2) };
    assert_eq!(written, needed);
    assert_eq!(&short, b"st");

    acacia_handle_release(handle);
}

#[test]
fn text_asset_text_on_a_non_text_handle_returns_negative() {
    let len = unsafe { acacia_text_asset_text(99999, std::ptr::null_mut(), 0) };
    assert_eq!(len, -1);
}

#[cfg(feature = "acacia-rendering")]
#[test]
fn texture_asset_metadata_reports_format_and_mips() {
    let handle = make_loaded_image_handle(acacia_image::Texture {
        width: 4,
        height: 4,
        format: acacia_image::ImageFormat::Bc7,
        data: vec![0; 16],
        mips: vec![acacia_image::ImageMip {
            width: 2,
            height: 2,
            data: vec![0; 16],
        }],
    });

    assert_eq!(acacia_texture_asset_width(handle), 4);
    assert_eq!(acacia_texture_asset_height(handle), 4);
    assert_eq!(acacia_texture_asset_format(handle), 1);
    assert_eq!(acacia_texture_asset_mip_count(handle), 2);
    assert_eq!(acacia_handle_release(handle), StatusCode::Ok);
}

#[cfg(feature = "acacia-audio")]
#[test]
fn audio_clip_load_type_reports_buffer() {
    let handle = make_loaded_audio_clip_handle(acacia_audio::AudioClip::buffered(
        Arc::from([0.0f32, 0.0].as_slice()),
        48_000,
        1,
        2,
        2.0 / 48_000.0,
    ));

    assert_eq!(acacia_audio_clip_load_type(handle), 0);
}

#[cfg(feature = "acacia-audio")]
#[test]
fn audio_clip_load_type_reports_streaming() {
    let handle = make_loaded_audio_clip_handle(acacia_audio::AudioClip::streaming(
        std::path::PathBuf::from("music.ogg"),
        acacia_audio::AudioCodec::Vorbis,
        48_000,
        2,
        96_000,
        2.0,
    ));

    assert_eq!(acacia_audio_clip_load_type(handle), 1);
}

#[cfg(feature = "acacia-rendering3d")]
#[test]
fn material_asset_scalars_invalid_handle_return_negative() {
    assert_eq!(acacia_material_asset_metallic(99999), -1.0);
    assert_eq!(acacia_material_asset_roughness(99999), -1.0);
}
