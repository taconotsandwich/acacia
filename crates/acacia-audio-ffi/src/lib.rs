mod component_probe;
mod loaded_asset;

pub fn register() {
    struct Package;
    acacia_scripting_ffi::ffi::component_probe::register_component_probe::<Package>(
        component_probe::exists,
    );
    loaded_asset::register();
}

#[cfg(test)]
#[path = "tests/catalog.rs"]
mod catalog_tests;
