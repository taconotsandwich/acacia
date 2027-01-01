pub fn register() {
    struct Package;

    crate::camera2d::register();
    acacia_scripting_ffi::ffi::component_probe::register_component_probe::<Package>(crate::component_probe::exists);
    acacia_scripting_core::requested_assets::register::<Package>(&[
        "acacia.render2d.textureatlas",
        "acacia.render2d.sprite",
        "acacia.render.renderer2d",
        "acacia.render2d.spritesfeature",
    ]);
    crate::retain_domain_ffi_exports();
}
