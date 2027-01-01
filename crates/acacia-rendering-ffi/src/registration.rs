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
        <acacia_render::render_texture_asset::RenderTexture as acacia_core::Asset>::TYPE_NAME,
        "acacia.shader.shader",
        "acacia.text.font",
        "acacia.render.renderpipeline",
        "acacia.render.sortlayersettings",
        "acacia.uipaint.uioverlayfeature",
        "acacia.uipaint.uiscreencamerafeature",
        "acacia.uipaint.uiworldspacefeature",
    ]);
    #[cfg(feature = "post")]
    {
        struct Post;
        acacia_scripting_core::requested_assets::register::<Post>(&[
            "acacia.post.bloomfeature",
            "acacia.post.colorgradingfeature",
            "acacia.post.tonemapfeature",
            "acacia.post.antialiasingfeature",
            "acacia.post.compositefeature",
        ]);
    }
    crate::loaded_asset::register();
    crate::retain_domain_ffi_exports();
}
