pub fn register() {
    struct Package;
    crate::commands::register();
    crate::loaded_assets::register();
    acacia_scripting_ffi::ffi::component_probe::register_component_probe::<Package>(
        crate::component_probe::exists,
    );
    crate::retain_domain_ffi_exports();
}
