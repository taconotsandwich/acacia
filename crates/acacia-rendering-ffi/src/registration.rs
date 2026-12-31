pub fn register() {
    struct Package;
    acacia_scripting_ffi::ffi::component_probe::register_component_probe::<Package>(|world, entity, kind| match kind {
        65 => acacia_scripting_ffi::component_exists!(65, world, entity, acacia_render::TextRenderer),
        86 => acacia_scripting_ffi::component_exists!(86, world, entity, acacia_render::CameraRenderOverrides),
        _ => None,
    });
    acacia_scripting_core::requested_assets::register::<Package>(&[
        <acacia_image::Texture as acacia_core::Asset>::TYPE_NAME,
        <acacia_render::material::MaterialInstance as acacia_core::Asset>::TYPE_NAME,
        <acacia_render::render_texture_asset::RenderTextureAsset as acacia_core::Asset>::TYPE_NAME,
        "acacia.shader.shader",
        "acacia.text.font",
    ]);
    crate::loaded_asset::register();
    crate::retain_domain_ffi_exports();
}
