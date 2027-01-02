use acacia_audio_core::engine::AudioClipInternal;
use std::sync::Arc;

use acacia_audio_core::clip::{AudioClip, AudioCodec};
use acacia_core::AssetId;
use acacia_loader::handle::{Handle, UntypedHandle};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::assets::alloc_asset_handle;
use acacia_scripting_ffi::ffi::asset::acacia_asset_handle_release;
use acacia_scripting_ffi::ffi::asset::loaded::acacia_audio_clip_load_type;

fn make_loaded_audio_clip_handle(clip: AudioClip) -> u64 {
    let handle = Handle::<AudioClip>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    assert!(acacia_loader::engine::handle_set_loaded(&handle, clip));
    alloc_asset_handle(UntypedHandle::from_typed(&handle))
}

#[test]
fn audio_clip_load_type_reports_buffer() {
    crate::register();
    let handle = make_loaded_audio_clip_handle(AudioClip::buffered(
        Arc::from([0.0f32, 0.0].as_slice()),
        48_000,
        1,
        2,
        2.0 / 48_000.0,
    ));

    assert_eq!(acacia_audio_clip_load_type(handle), 0);
    assert_eq!(acacia_asset_handle_release(handle), StatusCode::Ok);
}

#[test]
fn audio_clip_load_type_reports_streaming() {
    crate::register();
    let handle = make_loaded_audio_clip_handle(acacia_audio_core::engine::streaming_clip(
        std::path::PathBuf::from("music.ogg"),
        AudioCodec::Vorbis,
        48_000,
        2,
        96_000,
        2.0,
    ));

    assert_eq!(acacia_audio_clip_load_type(handle), 1);
    assert_eq!(acacia_asset_handle_release(handle), StatusCode::Ok);
}
