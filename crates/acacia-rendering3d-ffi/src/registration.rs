pub fn register() {
    struct Package;
    crate::commands::register();
    crate::loaded_assets::register();
    acacia_rendering_ffi::render_pipeline::register_pipeline_prepare_hook::<Package>(crate::render_pipeline::prepare);
    acacia_scripting_core::requested_assets::register::<Package>(&[
        <acacia_mesh::Mesh as acacia_core::Asset>::TYPE_NAME,
        <acacia_light3d::LightmapData as acacia_core::Asset>::TYPE_NAME,
        <acacia_light3d::ProbeVolumeData as acacia_core::Asset>::TYPE_NAME,
        <acacia_light3d::ReflectionProbeData as acacia_core::Asset>::TYPE_NAME,
        <acacia_material::DiffusionProfile as acacia_core::Asset>::TYPE_NAME,
        acacia_scripting_ffi::ffi::asset::MATERIAL_REQUEST_TYPE_NAME,
    ]);
    acacia_scripting_ffi::ffi::asset::register_material_request_matcher::<Package>(material_request_matches);
    acacia_scripting_ffi::ffi::component_probe::register_component_probe::<Package>(crate::component_probe::exists);
    crate::retain_domain_ffi_exports();
}

fn material_request_matches(catalog_type: &str) -> bool {
    use acacia_core::Asset;
    use acacia_material::{PbrMaterial, StylizedMaterial, UnlitMaterial};

    catalog_type == UnlitMaterial::TYPE_NAME
        || catalog_type == PbrMaterial::TYPE_NAME
        || catalog_type == StylizedMaterial::TYPE_NAME
}
