#[cfg(all(feature = "acacia-animation2d", feature = "acacia-animation3d"))]
pub mod animation;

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
