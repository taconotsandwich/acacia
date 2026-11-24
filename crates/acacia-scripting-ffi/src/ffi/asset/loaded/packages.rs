pub(super) fn register() {
    static REGISTER: std::sync::Once = std::sync::Once::new();
    REGISTER.call_once(|| {
        #[cfg(feature = "acacia-rendering")]
        super::register_loaded_asset_query(texture);
        #[cfg(feature = "acacia-rendering3d")]
        {
            super::register_loaded_asset_query(mesh);
            super::register_loaded_asset_query(material);
            super::register_loaded_asset_query(diffusion_profile);
        }
        #[cfg(feature = "acacia-audio")]
        super::register_loaded_asset_query(audio_clip);
        #[cfg(feature = "acacia-animation3d")]
        super::register_loaded_asset_query(animation_clip);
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

#[cfg(feature = "acacia-rendering3d")]
fn mesh(handle: u64) -> Option<super::info::MeshInfo> {
    let asset = acacia_scripting_core::assets::loaded_asset::<acacia_mesh::Mesh>(handle)?;
    Some(super::info::MeshInfo {
        vertex_count: asset.vertex_count(),
        index_count: asset.index_count(),
        bounds: [
            asset.bounds.min[0],
            asset.bounds.min[1],
            asset.bounds.min[2],
            asset.bounds.max[0],
            asset.bounds.max[1],
            asset.bounds.max[2],
        ],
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

#[cfg(feature = "acacia-rendering3d")]
fn material(handle: u64) -> Option<super::info::MaterialInfo> {
    use acacia_material::{LitMaterial, PbrMaterial, UnlitMaterial};
    use acacia_scripting_core::assets::loaded_asset;
    if let Some(asset) = loaded_asset::<UnlitMaterial>(handle) {
        return Some(super::info::MaterialInfo {
            base_color: asset.base_color,
            metallic: 0.0,
            roughness: 0.0,
        });
    }
    if let Some(asset) = loaded_asset::<LitMaterial>(handle) {
        return Some(super::info::MaterialInfo {
            base_color: asset.base_color,
            metallic: 0.0,
            roughness: 0.0,
        });
    }
    let asset = loaded_asset::<PbrMaterial>(handle)?;
    Some(super::info::MaterialInfo {
        base_color: asset.base_color,
        metallic: asset.metallic,
        roughness: asset.roughness,
    })
}

#[cfg(feature = "acacia-rendering3d")]
fn diffusion_profile(handle: u64) -> Option<super::info::DiffusionProfileInfo> {
    let profile =
        acacia_scripting_core::assets::loaded_asset::<acacia_material::DiffusionProfile>(handle)?;
    Some(super::info::DiffusionProfileInfo {
        values: [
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
        ],
    })
}

#[cfg(feature = "acacia-animation3d")]
fn animation_clip(handle: u64) -> Option<super::info::AnimationClipInfo> {
    let asset =
        acacia_scripting_core::assets::loaded_asset::<acacia_animation3d::AnimationClip3D>(handle)?;
    Some(super::info::AnimationClipInfo {
        duration: asset.duration,
        sample_rate: asset.sample_rate,
        track_count: asset.tracks.track_count(),
    })
}
