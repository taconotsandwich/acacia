use acacia_image::{ImageFormat, Texture};
use acacia_rhi::{AstcBlock, AstcChannel, TextureFormat as RhiTextureFormat};
use acacia_scripting_ffi::ffi::asset::loaded::info::TextureInfo;
use acacia_scripting_ffi::ffi::asset::loaded::register_loaded_asset_query;

pub(crate) fn register() {
    register_loaded_asset_query(texture);
}

fn texture(handle: u64) -> Option<TextureInfo> {
    let asset = acacia_scripting_core::assets::loaded_asset::<Texture>(handle)?;
    let rhi_format = match acacia_image::engine::texture_format(&asset) {
        ImageFormat::Rgba8 => RhiTextureFormat::Rgba8Unorm,
        ImageFormat::Bc7 => RhiTextureFormat::Bc7RgbaUnorm,
        ImageFormat::Astc4x4 => RhiTextureFormat::Astc {
            block: AstcBlock::B4x4,
            channel: AstcChannel::Unorm,
        },
        ImageFormat::Etc2 => RhiTextureFormat::Etc2Rgba8Unorm,
    };
    Some(TextureInfo {
        width: asset.width(),
        height: asset.height(),
        format: i32::from(rhi_format.stable_code()),
        mip_count: asset.mip_level_count(),
    })
}

#[cfg(test)]
#[path = "tests/loaded_asset/mod.rs"]
mod tests;
