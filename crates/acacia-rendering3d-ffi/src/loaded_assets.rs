pub(super) fn register() {
    use acacia_scripting_ffi::ffi::asset::loaded::register_loaded_asset_query;
    register_loaded_asset_query(mesh);
    register_loaded_asset_query(material);
    register_loaded_asset_query(diffusion_profile);
}

fn mesh(handle: u64) -> Option<acacia_scripting_ffi::ffi::asset::loaded::info::MeshInfo> {
    let asset = acacia_scripting_core::assets::loaded_asset::<acacia_mesh::Mesh>(handle)?;
    let bounds = asset.bounds();
    Some(acacia_scripting_ffi::ffi::asset::loaded::info::MeshInfo {
        vertex_count: asset.vertex_count(),
        index_count: asset.index_count(),
        bounds: [
            bounds.min().x,
            bounds.min().y,
            bounds.min().z,
            bounds.max().x,
            bounds.max().y,
            bounds.max().z,
        ],
    })
}

fn material(handle: u64) -> Option<acacia_scripting_ffi::ffi::asset::loaded::info::MaterialInfo> {
    use acacia_material::{LitMaterial, PbrMaterial, UnlitMaterial};
    use acacia_scripting_core::assets::loaded_asset;
    if let Some(asset) = loaded_asset::<UnlitMaterial>(handle) {
        return Some(acacia_scripting_ffi::ffi::asset::loaded::info::MaterialInfo {
            base_color: asset.base_color(),
            metallic: 0.0,
            roughness: 0.0,
        });
    }
    if let Some(asset) = loaded_asset::<LitMaterial>(handle) {
        return Some(acacia_scripting_ffi::ffi::asset::loaded::info::MaterialInfo {
            base_color: asset.base_color(),
            metallic: 0.0,
            roughness: 0.0,
        });
    }
    let asset = loaded_asset::<PbrMaterial>(handle)?;
    Some(acacia_scripting_ffi::ffi::asset::loaded::info::MaterialInfo {
        base_color: asset.base_color(),
        metallic: asset.metallic(),
        roughness: asset.roughness(),
    })
}

fn diffusion_profile(handle: u64) -> Option<acacia_scripting_ffi::ffi::asset::loaded::info::DiffusionProfileInfo> {
    let profile = acacia_scripting_core::assets::loaded_asset::<acacia_material::DiffusionProfile>(handle)?;
    let scatter_color = profile.scatter_color();
    let transmission_tint = profile.transmission_tint();
    let thickness_range = profile.thickness_range();
    Some(acacia_scripting_ffi::ffi::asset::loaded::info::DiffusionProfileInfo {
        values: [
            scatter_color.x,
            scatter_color.y,
            scatter_color.z,
            profile.scatter_distance(),
            transmission_tint.x,
            transmission_tint.y,
            transmission_tint.z,
            profile.ior(),
            thickness_range.x,
            thickness_range.y,
        ],
    })
}
