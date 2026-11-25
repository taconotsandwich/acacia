use acacia_image::{ImageFormat, Texture};
use acacia_scripting_ffi::ffi::asset::loaded::info::TextureInfo;
use acacia_scripting_ffi::ffi::asset::loaded::register_loaded_asset_query;

pub(crate) fn register() {
    register_loaded_asset_query(texture);
}

fn texture(handle: u64) -> Option<TextureInfo> {
    let asset = acacia_scripting_core::assets::loaded_asset::<Texture>(handle)?;
    Some(TextureInfo {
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

#[cfg(test)]
#[path = "tests/loaded_asset/mod.rs"]
mod tests;
