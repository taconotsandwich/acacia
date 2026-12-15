pub fn register() {
    struct Package;
    acacia_scripting_core::requested_assets::register::<Package>(&[
        <acacia_image::Texture as acacia_core::Asset>::TYPE_NAME,
        "acacia.shader.shader",
    ]);
    crate::loaded_asset::register();
    crate::retain_domain_ffi_exports();
}
