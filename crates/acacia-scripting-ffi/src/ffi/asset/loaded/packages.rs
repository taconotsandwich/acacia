pub(super) fn register() {
    static REGISTER: std::sync::Once = std::sync::Once::new();
    REGISTER.call_once(|| {
        #[cfg(feature = "acacia-rendering")]
        super::register_loaded_asset_query(texture);
        #[cfg(feature = "acacia-audio")]
        super::register_loaded_asset_query(audio_clip);
    });
}

#[cfg(feature = "acacia-rendering")]
fn texture(handle: u64) -> Option<super::info::TextureInfo> {
    use acacia_image::{ImageFormat, Texture};
    let asset = acacia_scripting_core::assets::loaded_asset::<Texture>(handle)?;
    Some(super::info::TextureInfo {
        width: asset.width,
        height: asset.height,
        format: match asset.format {
            ImageFormat::Rgba8 => 0,
            ImageFormat::Bc7 => 1,
            ImageFormat::Astc4x4 => 2,
            ImageFormat::Etc2 => 3,
        },
        mip_count: asset.mip_count(),
    })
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
