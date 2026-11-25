pub(super) fn register() {
    static REGISTER: std::sync::Once = std::sync::Once::new();
    REGISTER.call_once(|| {
        #[cfg(feature = "acacia-audio")]
        super::register_loaded_asset_query(audio_clip);
    });
}

#[cfg(feature = "acacia-audio")]
fn audio_clip(handle: u64) -> Option<super::info::AudioClipInfo> {
    use acacia_audio::{AudioClip, AudioClipLoadType};
    let asset = acacia_scripting_core::assets::loaded_asset::<AudioClip>(handle)?;
    Some(super::info::AudioClipInfo {
        duration: asset.duration,
        channels: u32::from(asset.channels),
        sample_rate: asset.sample_rate,
        load_type: match asset.load_type {
            AudioClipLoadType::Buffer => 0,
            AudioClipLoadType::Streaming => 1,
        },
    })
}
