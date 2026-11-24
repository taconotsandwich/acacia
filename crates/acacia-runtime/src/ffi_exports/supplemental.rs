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
    #[cfg(all(feature = "acacia-tweening", feature = "test-fixtures"))]
    {
        retain!(acacia_tween::ffi::output_test_fixtures::acacia_test_tween_native_output_failure);
        retain!(acacia_tween::ffi::output_test_fixtures::acacia_test_tween_host_dispatch);
    }
    #[cfg(all(
        feature = "acacia-tweening",
        feature = "test-fixtures",
        feature = "acacia-audio"
    ))]
    {
        retain!(acacia_tween::ffi::audio_test_fixtures::acacia_test_tween_audio_voice);
    }
    #[cfg(all(
        feature = "acacia-tweening",
        feature = "test-fixtures",
        feature = "acacia-rendering2d",
        feature = "acacia-rendering3d"
    ))]
    {
        retain!(acacia_tween::ffi::camera_test_fixtures::acacia_test_tween_camera_create);
        retain!(acacia_tween::ffi::camera_test_fixtures::acacia_test_tween_camera_resize);
        retain!(acacia_tween::ffi::camera_test_fixtures::acacia_test_tween_camera_zoom);
    }
    #[cfg(all(
        feature = "acacia-tweening",
        feature = "test-fixtures",
        feature = "acacia-ui"
    ))]
    {
        retain!(acacia_tween::ffi::ui_test_fixtures::acacia_test_tween_ui_install);
        retain!(acacia_tween::ffi::ui_test_fixtures::acacia_test_tween_ui_element);
        retain!(acacia_tween::ffi::ui_test_fixtures::acacia_test_tween_ui_value);
        retain!(acacia_tween::ffi::ui_test_fixtures::acacia_test_tween_ui_change);
    }
    #[cfg(all(
        feature = "acacia-tweening",
        feature = "test-fixtures",
        feature = "acacia-rendering3d"
    ))]
    {
        retain!(acacia_tween::ffi::material_test_fixtures::acacia_test_tween_material_install);
        retain!(acacia_tween::ffi::material_test_fixtures::acacia_test_tween_material_property_key);
        retain!(acacia_tween::ffi::material_test_fixtures::acacia_test_tween_material_change);
        retain!(
            acacia_tween::ffi::material_test_fixtures::acacia_test_tween_material_override_present
        );
    }
    #[cfg(all(feature = "internal-navigation", feature = "test-fixtures"))]
    retain_navigation_test_exports();
    #[cfg(feature = "acacia-input")]
    retain_input_test_exports();
    #[cfg(all(
        feature = "acacia-animation2d",
        feature = "acacia-animation3d",
        feature = "test-fixtures"
    ))]
    retain_animation_test_exports();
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

#[cfg(all(
    feature = "acacia-animation2d",
    feature = "acacia-animation3d",
    feature = "test-fixtures"
))]
fn retain_animation_test_exports() {
    use acacia_script_cs::ffi::animation_test_fixtures as fixtures;
    retain!(fixtures::acacia_test_animation_world_install);
    retain!(fixtures::acacia_test_animation_world_uninstall);
    retain!(fixtures::acacia_test_animation_load_sprite_clip);
    retain!(fixtures::acacia_test_animation_step);
    retain!(fixtures::acacia_test_animation_begin_script);
    retain!(fixtures::acacia_test_animation_end_script);
    retain!(fixtures::acacia_test_animation_load_pose_clip);
    retain!(fixtures::acacia_test_animation_load_montage);
    retain!(fixtures::acacia_test_animation_load_graph);
    retain!(fixtures::acacia_test_animator3d_attach);
    retain!(fixtures::acacia_test_animation_catalog_unloadable);
}

#[cfg(all(feature = "internal-navigation", feature = "test-fixtures"))]
fn retain_navigation_test_exports() {
    retain!(acacia_navigation_core::ffi::acacia_tiled_nav_bake_test_grid_tile);
    retain!(acacia_navigation_core::ffi::acacia_tiled_nav_free_test_bytes);
    retain!(acacia_navigation_core::ffi::acacia_test_world_install);
    retain!(acacia_navigation_core::ffi::acacia_test_world_register_component);
    retain!(acacia_navigation_core::ffi::acacia_test_world_uninstall);
}

#[cfg(feature = "acacia-input")]
fn retain_input_test_exports() {
    retain!(acacia_script_cs::ffi::input::acacia_input_test_key_name);
    retain!(acacia_script_cs::ffi::input::acacia_input_test_world_advance_frame);
    retain!(acacia_script_cs::ffi::input::acacia_input_test_world_declare_scheme);
    retain!(acacia_script_cs::ffi::input::acacia_input_test_world_hold_keys);
    retain!(acacia_script_cs::ffi::input::acacia_input_test_world_inject_button);
    retain!(acacia_script_cs::ffi::input::acacia_input_test_world_install);
    retain!(acacia_script_cs::ffi::input::acacia_input_test_world_load_actions);
    retain!(acacia_script_cs::ffi::input::acacia_input_test_world_step_fixed);
    retain!(acacia_script_cs::ffi::input::acacia_input_test_world_text);
    retain!(acacia_script_cs::ffi::input::acacia_input_test_world_uninstall);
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
    retain!(acacia_net::ffi::acacia_net_message_type_id_from_path);
    retain!(acacia_net::ffi::acacia_net_stop);
    retain!(acacia_net::ffi::acacia_net_authenticated_abi_v1);
    retain!(acacia_net::ffi::acacia_net_managed_validator_revoke_v1);
    retain!(acacia_net::ffi::acacia_net_authenticated_identity_v1);
    retain!(acacia_net::ffi::acacia_net_server_start);
    retain!(acacia_net::ffi::acacia_net_quic_connect_webpki_authenticated_v1);
    retain!(acacia_net::ffi::acacia_net_quic_connect_custom_roots_authenticated_v1);
    retain!(acacia_net::ffi::acacia_net_quic_connect_pinned_certificate_authenticated_v1);
    retain!(acacia_net::ffi::acacia_net_quic_generate_local_development_identity);
    retain!(acacia_net::ffi::acacia_net_standalone_create_quic_server_authenticated_v1);
    retain!(acacia_net::ffi::acacia_net_disconnect);
    retain!(acacia_net::ffi::acacia_net_connections);
    retain!(acacia_net::ffi::acacia_net_register_send);
    retain!(acacia_net::ffi::acacia_net_register_recv);
    retain!(acacia_net::ffi::acacia_net_send_bytes);
    retain!(acacia_net::ffi::acacia_net_broadcast_bytes);
    retain!(acacia_net::ffi::acacia_net_inbox_drain);
    retain!(acacia_net::ffi::acacia_net_inbox_len);
    retain!(acacia_net::ffi::acacia_net_inbox_next_payload_len);
    retain!(acacia_net::ffi::acacia_net_drain_events);
    retain!(acacia_net::ffi::acacia_net_rpc_send);
    retain!(acacia_net::ffi::acacia_net_standalone_create);
    retain!(acacia_net::ffi::acacia_net_standalone_tick);
    retain!(acacia_net::ffi::acacia_net_standalone_destroy);
    retain!(acacia_net::ffi::acacia_net_local_client_id);
}
