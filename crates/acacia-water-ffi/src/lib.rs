mod component_probe;

pub fn register() {
    struct Package;
    acacia_scripting_ffi::ffi::component_probe::register_component_probe::<Package>(
        component_probe::exists,
    );
}

#[cfg(test)]
#[path = "tests/component_probe.rs"]
mod component_probe_tests;
