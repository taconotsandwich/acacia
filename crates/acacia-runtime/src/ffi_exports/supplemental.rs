use super::retain_ffi_symbol;

macro_rules! retain {
    ($symbol:path) => {
        retain_ffi_symbol($symbol as *const () as usize);
    };
}

// Supplement: current FFI exports not yet represented by the API model. Retain
// them here until the descriptors generate them with the managed surface.
pub(super) fn retain_supplemental_ffi_exports() {
    retain_application_path_exports();
    retain_script_quarantine_exports();
    #[cfg(feature = "internal-navigation")]
    retain_navigation_test_exports();
    #[cfg(feature = "internal-server-http")]
    retain_http_exports();
    #[cfg(all(not(target_arch = "wasm32"), feature = "acacia-networking"))]
    retain_net_exports();
}

fn retain_application_path_exports() {
    retain!(acacia_script_cs::ffi::application::acacia_application_native_library_directory);
    retain!(acacia_script_cs::ffi::application::acacia_application_native_resource_directory);
}

fn retain_script_quarantine_exports() {
    retain!(acacia_script_cs::ffi::script::acacia_script_quarantine_count);
    retain!(acacia_script_cs::ffi::script::acacia_script_quarantine_get_name);
}

#[cfg(feature = "internal-navigation")]
fn retain_navigation_test_exports() {
    retain!(acacia_navigation_core::ffi::acacia_tiled_nav_bake_test_grid_tile);
    retain!(acacia_navigation_core::ffi::acacia_tiled_nav_free_test_bytes);
    retain!(acacia_navigation_core::ffi::acacia_test_world_install);
    retain!(acacia_navigation_core::ffi::acacia_test_world_uninstall);
}

#[cfg(feature = "internal-server-http")]
fn retain_http_exports() {
    retain!(acacia_http::ffi::acacia_http_abi_v1);
    retain!(acacia_http::ffi::acacia_http_server_register_pump_callback);
    retain!(acacia_http::ffi::acacia_http_server_register_route);
    retain!(acacia_http::ffi::acacia_http_server_clear_routes);
    retain!(acacia_http::ffi::acacia_http_server_start);
    retain!(acacia_http::ffi::acacia_http_server_begin_stop);
    retain!(acacia_http::ffi::acacia_http_server_report_fatal_error);
    retain!(acacia_http::ffi::acacia_http_server_stop);
    retain!(acacia_http::ffi::acacia_http_server_set_ready);
    retain!(acacia_http::ffi::acacia_http_server_status);
    retain!(acacia_http::ffi::acacia_http_server_bound_address);
    retain!(acacia_http::ffi::acacia_http_server_stats);
    retain!(acacia_http::ffi::acacia_http_server_request_probe);
    retain!(acacia_http::ffi::acacia_http_server_request_copy);
    retain!(acacia_http::ffi::acacia_http_server_aborted_drain);
    retain!(acacia_http::ffi::acacia_http_server_complete);
}

#[cfg(all(not(target_arch = "wasm32"), feature = "acacia-networking"))]
fn retain_net_exports() {
    acacia_net::ffi::retain_managed_exports();
}
