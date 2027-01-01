pub fn register() {
    struct Package;
    crate::commands::register();
    crate::loaded_assets::register();
    acacia_scripting_core::requested_assets::register::<Package>(&[
        <acacia_mesh::Mesh as acacia_core::Asset>::TYPE_NAME,
        <acacia_light3d::LightmapData as acacia_core::Asset>::TYPE_NAME,
        <acacia_light3d::ProbeVolumeData as acacia_core::Asset>::TYPE_NAME,
        <acacia_light3d::ReflectionProbeData as acacia_core::Asset>::TYPE_NAME,
        <acacia_material::DiffusionProfile as acacia_core::Asset>::TYPE_NAME,
        acacia_scripting_ffi::ffi::asset::MATERIAL_REQUEST_TYPE_NAME,
        "acacia.render.renderer3d",
        "acacia.light3d.lightingbakeprofile",
        "acacia.render2d.worldspritesfeature",
        "acacia.render3d.shadowfeature",
        "acacia.render3d.lightclustersfeature",
        "acacia.render3d.volumetricfeature",
        "acacia.render3d.contactshadowfeature",
        "acacia.render3d.subsurfacefeature",
        "acacia.render3d.ssaofeature",
        "acacia.render3d.depthoffieldfeature",
        "acacia.render3d.motionblurfeature",
        "acacia.render3d.temporalantialiasingfeature",
        "acacia.render3d.skyfeature",
        "acacia.render3d.indirectdrawfeature",
        "acacia.render3d.opaquefeature",
        "acacia.render3d.transparentfeature",
        "acacia.render3d.gbufferfeature",
        "acacia.render3d.depthcopyfeature",
        "acacia.render3d.deferredlightingfeature",
        "acacia.render3d.decalfeature",
        "acacia.render3d.gpucullfeature",
        "acacia.render3d.hizbuildfeature",
        "acacia.render3d.skinnedmeshdeformfeature",
        "acacia.render3d.ssrfeature",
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
