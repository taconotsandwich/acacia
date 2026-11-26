use acacia_audio_core::clip::{AudioClip, AudioClipLoadType};
use acacia_scripting_ffi::ffi::asset::loaded::info::AudioClipInfo;
use acacia_scripting_ffi::ffi::asset::loaded::register_loaded_asset_query;

pub(crate) fn register() {
    register_loaded_asset_query(audio_clip);
}

fn audio_clip(handle: u64) -> Option<AudioClipInfo> {
    let asset = acacia_scripting_core::assets::loaded_asset::<AudioClip>(handle)?;
    Some(AudioClipInfo {
        duration: asset.duration,
        channels: u32::from(asset.channels),
        sample_rate: asset.sample_rate,
        load_type: match asset.load_type {
            AudioClipLoadType::Buffer => 0,
            AudioClipLoadType::Streaming => 1,
        },
    })
}

#[cfg(test)]
#[path = "tests/loaded_asset/mod.rs"]
mod tests;
