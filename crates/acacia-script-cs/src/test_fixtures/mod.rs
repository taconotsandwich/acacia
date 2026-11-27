#[cfg(feature = "acacia-tweening")]
pub mod tween;

#[cfg(all(feature = "acacia-animation2d", feature = "acacia-animation3d"))]
pub mod animation;

#[cfg(feature = "acacia-input")]
use acacia_input_ffi::{
    acacia_input_test_key_name, acacia_input_test_world_advance_frame,
    acacia_input_test_world_declare_scheme, acacia_input_test_world_hold_keys,
    acacia_input_test_world_inject_button, acacia_input_test_world_install,
    acacia_input_test_world_load_actions, acacia_input_test_world_step_fixed,
    acacia_input_test_world_text, acacia_input_test_world_uninstall,
};

#[cfg(feature = "acacia-input")]
acacia_scripting_core::domain_ffi_exports! {
    domain: "input-test-fixtures",
    exports: [
        acacia_input_test_key_name,
        acacia_input_test_world_advance_frame,
        acacia_input_test_world_declare_scheme,
        acacia_input_test_world_hold_keys,
        acacia_input_test_world_inject_button,
        acacia_input_test_world_install,
        acacia_input_test_world_load_actions,
        acacia_input_test_world_step_fixed,
        acacia_input_test_world_text,
        acacia_input_test_world_uninstall,
    ],
}

/// Run the package FFI registration an engine host runs when it builds
/// [`crate::ScriptingPlugin`]. The managed engine tests load the runtime
/// library without building an app, so they call this once on load.
#[cfg_attr(
    all(windows, target_env = "msvc"),
    acacia_scripting_core::abi::native_export
)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_test_package_ffi_register() {
    crate::package_ffi::register();
}
