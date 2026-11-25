pub fn register() {
    struct Package;

    acacia_scripting_ffi::package_hooks::register_plugin_build_hook::<Package>(
        crate::camera2d::install_projection_adapters,
    );
    acacia_scripting_ffi::ffi::component_probe::register_component_probe::<Package>(
        crate::component_probe::exists,
    );
    acacia_rendering_ffi::render_pipeline::register_pipeline_prepare_hook::<Package>(
        crate::render_pipeline::prepare,
    );
    crate::retain_domain_ffi_exports();
}
