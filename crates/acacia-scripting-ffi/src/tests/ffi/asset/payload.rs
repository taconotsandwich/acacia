#[cfg(feature = "acacia-rendering3d")]
use std::mem::MaybeUninit;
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
use crate::ffi::asset::{
    acacia_material_asset_metallic, acacia_material_asset_roughness,
    acacia_material_diffusion_profile_values,
};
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
    // SAFETY: the export rejects the negative length before writing `buffer`.
    let len = unsafe { acacia_binary_asset_bytes(99999, buffer.as_mut_ptr(), -1) };
    assert_eq!(len, -1);
}

/// The two-call protocol: ask with no buffer to learn the length, then ask
/// again with one that size. Both calls answer the full length; only the second
/// writes.
#[test]
fn text_asset_text_reports_length_before_it_copies() {
    let handle = make_loaded_text_handle("story");

    // SAFETY: a null pointer with length 0 asks for the length only.
    let needed = unsafe { acacia_text_asset_text(handle, std::ptr::null_mut(), 0) };
    assert_eq!(needed, "story".len() as i32);

    let mut buffer = vec![0u8; needed as usize];
    // SAFETY: `buffer` is `needed` writable bytes.
    let written = unsafe { acacia_text_asset_text(handle, buffer.as_mut_ptr(), needed) };
    assert_eq!(written, needed);
    assert_eq!(std::str::from_utf8(&buffer).unwrap(), "story");

    // A buffer shorter than the text still reports the full length and copies
    // only what fits.
    let mut short = [0u8; 2];
    // SAFETY: `short` is 2 writable bytes.
    let written = unsafe { acacia_text_asset_text(handle, short.as_mut_ptr(), 2) };
    assert_eq!(written, needed);
    assert_eq!(&short, b"st");

    acacia_handle_release(handle);
}

#[test]
fn text_asset_text_on_a_non_text_handle_returns_negative() {
    // SAFETY: a null pointer with length 0 asks for the length only.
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

#[cfg(feature = "acacia-rendering3d")]
#[test]
fn diffusion_profile_values_copy_every_field_in_order() {
    use acacia_core::AssetId;
    use acacia_loader::handle::{Handle, UntypedHandle};
    use acacia_material::DiffusionProfile;
    use acacia_scripting_core::StatusCode;
    use acacia_scripting_core::assets::alloc_asset_handle;
    use glam::{Vec2, Vec3};

    let typed = Handle::<DiffusionProfile>::new(AssetId::new());
    typed.set_loading();
    assert!(typed.set_loaded(DiffusionProfile {
        scatter_color: Vec3::new(1.0, 0.4, 0.25),
        scatter_distance: 0.004,
        transmission_tint: Vec3::new(0.9, 0.3, 0.2),
        ior: 1.33,
        thickness_range: Vec2::new(0.001, 0.01),
    }));
    let handle = alloc_asset_handle(UntypedHandle::from_typed(&typed));

    let mut values = MaybeUninit::<[f32; 10]>::uninit();
    let status = acacia_material_diffusion_profile_values(handle, Some(&mut values));

    assert_eq!(status, StatusCode::Ok);
    assert_eq!(
        // SAFETY: the export returned `Ok`, and its only `Ok` path is `out_ptr.write(values)`,
        // which initializes all ten `f32`s of this slot.
        unsafe { values.assume_init() },
        [1.0, 0.4, 0.25, 0.004, 0.9, 0.3, 0.2, 1.33, 0.001, 0.01]
    );
    assert_eq!(acacia_handle_release(handle), StatusCode::Ok);
}

#[cfg(feature = "acacia-rendering3d")]
#[test]
fn diffusion_profile_values_refuse_other_handles_and_a_null_output() {
    use acacia_scripting_core::StatusCode;

    let text = make_loaded_text_handle("not a profile");
    let mut values = MaybeUninit::new([0.0f32; 10]);

    for handle in [99999, text] {
        let status = acacia_material_diffusion_profile_values(handle, Some(&mut values));
        assert_eq!(status, StatusCode::InvalidArgument);
    }
    let status = acacia_material_diffusion_profile_values(text, None);
    assert_eq!(status, StatusCode::InvalidArgument);
    // SAFETY: the slot starts initialized and the export only stores whole values.
    let values = unsafe { values.assume_init() };
    assert_eq!(values, [0.0; 10], "a refused call writes nothing");

    acacia_handle_release(text);
}

#[cfg(feature = "acacia-rendering3d")]
#[test]
fn diffusion_profile_values_refuse_pending_and_released_profiles() {
    use acacia_core::AssetId;
    use acacia_loader::handle::{Handle, UntypedHandle};
    use acacia_material::DiffusionProfile;
    use acacia_scripting_core::StatusCode;
    use acacia_scripting_core::assets::alloc_asset_handle;

    let typed = Handle::<DiffusionProfile>::new(AssetId::new());
    typed.set_loading();
    let handle = alloc_asset_handle(UntypedHandle::from_typed(&typed));
    let mut values = MaybeUninit::new([42.0f32; 10]);
    assert_eq!(
        acacia_material_diffusion_profile_values(handle, Some(&mut values)),
        StatusCode::InvalidArgument
    );
    // SAFETY: the slot starts initialized and the export only stores whole values.
    assert_eq!(unsafe { values.assume_init() }, [42.0; 10]);
    assert!(typed.set_loaded(DiffusionProfile::default()));
    assert_eq!(acacia_handle_release(handle), StatusCode::Ok);
    assert_eq!(
        acacia_material_diffusion_profile_values(handle, Some(&mut values)),
        StatusCode::InvalidArgument
    );
    // SAFETY: the slot starts initialized and the export only stores whole values.
    assert_eq!(unsafe { values.assume_init() }, [42.0; 10]);
}
