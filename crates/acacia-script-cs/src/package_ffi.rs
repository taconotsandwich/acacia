pub fn register() {
    #[cfg(feature = "acacia-tweening")]
    acacia_tween_ffi::register();
    #[cfg(feature = "acacia-behavior")]
    acacia_behavior_ffi::register();
    #[cfg(feature = "acacia-audio")]
    acacia_audio_ffi::register();
    #[cfg(feature = "acacia-rendering")]
    {
        acacia_rendering_ffi::register();
        acacia_gizmos_ffi::register();
    }
    #[cfg(feature = "acacia-rendering2d")]
    acacia_rendering2d_ffi::register();
    #[cfg(feature = "acacia-lighting2d")]
    acacia_lighting2d_ffi::register();
    #[cfg(feature = "acacia-rendering3d")]
    acacia_rendering3d_ffi::register();
    #[cfg(feature = "acacia-animation3d")]
    acacia_animation3d_ffi::register();
    #[cfg(feature = "acacia-animation2d")]
    acacia_animation2d_ffi::register();
    #[cfg(feature = "acacia-navigation")]
    acacia_navigation_ffi::register();
    #[cfg(feature = "acacia-navigation2d")]
    acacia_navigation2d_ffi::register();
    #[cfg(feature = "acacia-navigation3d")]
    acacia_navigation3d_ffi::register();
    #[cfg(feature = "acacia-particles2d")]
    acacia_particles2d_ffi::register();
    #[cfg(feature = "acacia-particles3d")]
    acacia_particles3d_ffi::register();
    #[cfg(feature = "acacia-input")]
    acacia_input_ffi::register();
    #[cfg(feature = "acacia-collections")]
    acacia_collections_ffi::register();
    #[cfg(feature = "acacia-compute")]
    acacia_compute_ffi::register();
    #[cfg(feature = "acacia-video")]
    acacia_video_ffi::register();
    #[cfg(feature = "acacia-window")]
    acacia_window_ffi::register();
    #[cfg(feature = "acacia-ui")]
    acacia_ui_ffi::register();
    #[cfg(feature = "acacia-persistence")]
    acacia_persistence_ffi::register();
    #[cfg(feature = "acacia-http-server")]
    acacia_http_server_ffi::register();
    #[cfg(feature = "acacia-networking")]
    acacia_net::ffi::register();
    #[cfg(feature = "acacia-terrain2d")]
    acacia_terrain2d_ffi::register();
    #[cfg(feature = "acacia-terrain3d")]
    acacia_terrain3d_ffi::register();
    #[cfg(feature = "acacia-tilemap")]
    acacia_tilemap_ffi::register();
    #[cfg(feature = "acacia-tilemap3d")]
    acacia_tilemap3d_ffi::register();
    #[cfg(feature = "acacia-cloth")]
    acacia_cloth_ffi::register();
    #[cfg(feature = "acacia-environment3d")]
    acacia_environment3d_ffi::register();
    #[cfg(feature = "acacia-water")]
    acacia_water_ffi::register();
    #[cfg(feature = "acacia-physics3d")]
    acacia_physics3d_ffi::register();
    #[cfg(feature = "acacia-physics2d")]
    acacia_physics2d_ffi::register();
}

/// Run the package FFI registration an engine host runs when it builds
/// [`crate::ScriptingPlugin`]. The managed engine tests load the runtime
/// library without building an app, so they call this once on load.
#[cfg(feature = "test-fixtures")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_scripting_core::abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_test_package_ffi_register() {
    register();
}
