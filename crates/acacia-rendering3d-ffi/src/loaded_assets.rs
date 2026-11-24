pub(super) fn register() {
    use acacia_scripting_ffi::ffi::asset::loaded::register_loaded_asset_query;
    register_loaded_asset_query(mesh);
    register_loaded_asset_query(material);
    register_loaded_asset_query(diffusion_profile);
}

fn mesh(handle: u64) -> Option<acacia_scripting_ffi::ffi::asset::loaded::info::MeshInfo> {
    let asset = acacia_scripting_core::assets::loaded_asset::<acacia_mesh::Mesh>(handle)?;
    Some(acacia_scripting_ffi::ffi::asset::loaded::info::MeshInfo {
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

fn material(handle: u64) -> Option<acacia_scripting_ffi::ffi::asset::loaded::info::MaterialInfo> {
    use acacia_material::{LitMaterial, PbrMaterial, UnlitMaterial};
    use acacia_scripting_core::assets::loaded_asset;
    if let Some(asset) = loaded_asset::<UnlitMaterial>(handle) {
        return Some(
            acacia_scripting_ffi::ffi::asset::loaded::info::MaterialInfo {
                base_color: asset.base_color,
                metallic: 0.0,
                roughness: 0.0,
            },
        );
    }
    if let Some(asset) = loaded_asset::<LitMaterial>(handle) {
        return Some(
            acacia_scripting_ffi::ffi::asset::loaded::info::MaterialInfo {
                base_color: asset.base_color,
                metallic: 0.0,
                roughness: 0.0,
            },
        );
    }
    let asset = loaded_asset::<PbrMaterial>(handle)?;
    Some(
        acacia_scripting_ffi::ffi::asset::loaded::info::MaterialInfo {
            base_color: asset.base_color,
            metallic: asset.metallic,
            roughness: asset.roughness,
        },
    )
}

fn diffusion_profile(
    handle: u64,
) -> Option<acacia_scripting_ffi::ffi::asset::loaded::info::DiffusionProfileInfo> {
    let profile =
        acacia_scripting_core::assets::loaded_asset::<acacia_material::DiffusionProfile>(handle)?;
    Some(
        acacia_scripting_ffi::ffi::asset::loaded::info::DiffusionProfileInfo {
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
        },
    )
}
