#[cfg(any(
    feature = "acacia-audio",
    feature = "acacia-render2d",
    feature = "acacia-physics2d",
    feature = "internal-particles",
    feature = "acacia-terrain",
    feature = "internal-server-http",
    all(not(target_arch = "wasm32"), feature = "acacia-net")
))]
use super::retain_ffi_symbol;

#[cfg(any(
    feature = "acacia-audio",
    feature = "acacia-render2d",
    feature = "acacia-physics2d",
    feature = "internal-particles",
    feature = "acacia-terrain",
    feature = "internal-server-http",
    all(not(target_arch = "wasm32"), feature = "acacia-net")
))]
macro_rules! retain {
    ($symbol:path) => {
        retain_ffi_symbol($symbol as *const () as usize);
    };
}

// Supplement: current FFI exports not yet represented by the API model. Retain
// them here until the descriptors generate them with the managed surface.
pub(super) fn retain_supplemental_ffi_exports() {
    #[cfg(feature = "acacia-audio")]
    retain_audio_exports();
    #[cfg(feature = "acacia-render2d")]
    retain_render2d_exports();
    #[cfg(feature = "acacia-physics2d")]
    retain_physics2d_exports();
    #[cfg(feature = "internal-particles")]
    retain_particle_exports();
    #[cfg(feature = "acacia-terrain")]
    retain_terrain_exports();
    #[cfg(feature = "internal-server-http")]
    retain_http_exports();
    #[cfg(all(not(target_arch = "wasm32"), feature = "acacia-net"))]
    retain_net_exports();
}

#[cfg(feature = "acacia-audio")]
fn retain_audio_exports() {
    retain!(acacia_script_cs::ffi::audio::acacia_audio_play);
    #[cfg(feature = "internal-core3d")]
    retain!(acacia_script_cs::ffi::audio::acacia_audio_play_at);
    #[cfg(feature = "internal-core2d")]
    retain!(acacia_script_cs::ffi::audio::acacia_audio_play_at_2d);
    retain!(acacia_script_cs::ffi::audio_voice::acacia_audio_voice_set_pan);
    retain!(acacia_script_cs::ffi::audio_voice::acacia_audio_voice_get_pan);
    retain!(acacia_script_cs::ffi::audio_voice::acacia_audio_voice_get_state);
    retain!(acacia_script_cs::ffi::audio_mixer::acacia_audio_mixer_set_bus_paused);
    retain!(acacia_script_cs::ffi::audio_mixer::acacia_audio_mixer_get_bus_paused);
    #[cfg(feature = "internal-core3d")]
    retain!(acacia_script_cs::ffi::audio_source::acacia_audio_source3d_add);
    #[cfg(feature = "internal-core3d")]
    retain!(acacia_script_cs::ffi::audio_source::acacia_audio_source3d_play);
    #[cfg(feature = "internal-core3d")]
    retain!(acacia_script_cs::ffi::audio_source::acacia_audio_source3d_set_sound);
    #[cfg(feature = "internal-core3d")]
    retain!(acacia_script_cs::ffi::audio_source::acacia_audio_source3d_clear_sound);
    #[cfg(feature = "internal-core3d")]
    retain!(acacia_script_cs::ffi::audio_source::acacia_audio_source3d_has_sound);
    #[cfg(feature = "internal-core3d")]
    retain!(acacia_script_cs::ffi::audio_source::acacia_audio_source3d_pause_all);
    #[cfg(feature = "internal-core3d")]
    retain!(acacia_script_cs::ffi::audio_source::acacia_audio_source3d_resume_all);
    #[cfg(feature = "internal-core2d")]
    retain!(acacia_script_cs::ffi::audio_source::acacia_audio_source2d_add);
    #[cfg(feature = "internal-core2d")]
    retain!(acacia_script_cs::ffi::audio_source::acacia_audio_source2d_play);
    #[cfg(feature = "internal-core2d")]
    retain!(acacia_script_cs::ffi::audio_source::acacia_audio_source2d_set_sound);
    #[cfg(feature = "internal-core2d")]
    retain!(acacia_script_cs::ffi::audio_source::acacia_audio_source2d_clear_sound);
    #[cfg(feature = "internal-core2d")]
    retain!(acacia_script_cs::ffi::audio_source::acacia_audio_source2d_has_sound);
    #[cfg(feature = "internal-core2d")]
    retain!(acacia_script_cs::ffi::audio_source::acacia_audio_source2d_pause_all);
    #[cfg(feature = "internal-core2d")]
    retain!(acacia_script_cs::ffi::audio_source::acacia_audio_source2d_resume_all);
}

#[cfg(feature = "acacia-render2d")]
fn retain_render2d_exports() {
    retain!(acacia_script_cs::ffi::sprite_renderer::acacia_render2d_sprite_renderer2d_set_flip_x);
    retain!(acacia_script_cs::ffi::sprite_renderer::acacia_render2d_sprite_renderer2d_set_flip_y);
    retain!(acacia_script_cs::ffi::sprite_renderer::acacia_render2d_sprite_renderer2d_get_flip_x);
    retain!(acacia_script_cs::ffi::sprite_renderer::acacia_render2d_sprite_renderer2d_get_flip_y);
    retain!(acacia_script_cs::ffi::sprite_renderer::acacia_render2d_sprite_renderer2d_set_visible);
    retain!(acacia_script_cs::ffi::sprite_renderer::acacia_render2d_sprite_renderer2d_get_visible);
    retain!(
        acacia_script_cs::ffi::sprite_renderer::acacia_render2d_sprite_renderer2d_set_sorting_order
    );
    retain!(
        acacia_script_cs::ffi::sprite_renderer::acacia_render2d_sprite_renderer2d_get_sorting_order
    );
}

#[cfg(feature = "acacia-physics2d")]
fn retain_physics2d_exports() {
    retain!(acacia_script_cs::ffi::physics2d::acacia_entity_get_layers_2d);
    retain!(acacia_script_cs::ffi::physics2d::acacia_entity_set_layers_2d);
    retain!(acacia_script_cs::ffi::physics2d::acacia_collision_matrix_2d_get);
    retain!(acacia_script_cs::ffi::physics2d::acacia_collision_matrix_2d_set);
    retain!(acacia_script_cs::ffi::physics2d::acacia_collision_matrix_2d_enable);
    retain!(acacia_script_cs::ffi::physics2d::acacia_collision_matrix_2d_disable);
}

#[cfg(feature = "internal-particles")]
fn retain_particle_exports() {
    retain!(acacia_script_cs::ffi::particle_events::acacia_particle_death_events_read);
    retain!(acacia_script_cs::ffi::particle_events::acacia_particle_collision_events_read);
}

// Terrain tile content surface. Modeled in `api/terrain.toml` for C# binding
// generation, but the generated `ffi_retain.rs` is stale and does not yet
// cover terrain, so these are pinned here alongside the other hand-retained
// exports to survive the AOT-linked mobile targets.
#[cfg(feature = "acacia-terrain")]
fn retain_terrain_exports() {
    retain!(acacia_script_cs::ffi::terrain::acacia_terrain_create_tile);
    retain!(acacia_script_cs::ffi::terrain::acacia_terrain_update_tile);
    retain!(acacia_script_cs::ffi::terrain::acacia_terrain_write_heights);
    retain!(acacia_script_cs::ffi::terrain::acacia_terrain_read_heights);
    retain!(acacia_script_cs::ffi::terrain::acacia_terrain_release_tile);
    retain!(acacia_script_cs::ffi::terrain::acacia_terrain_get_tile_state);
}

#[cfg(feature = "internal-server-http")]
fn retain_http_exports() {
    retain!(acacia_script_cs::acacia_get_last_error);
    retain!(acacia_script_cs::acacia_clear_error);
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

#[cfg(all(not(target_arch = "wasm32"), feature = "acacia-net"))]
fn retain_net_exports() {
    retain!(acacia_script_cs::acacia_get_last_error);
    retain!(acacia_script_cs::acacia_clear_error);
    retain!(acacia_net::ffi::acacia_net_message_type_id_from_path);
    retain!(acacia_net::ffi::acacia_net_stop);
    retain!(acacia_net::ffi::acacia_net_authenticated_abi_v1);
    retain!(acacia_net::ffi::acacia_net_managed_validator_revoke_v1);
    retain!(acacia_net::ffi::acacia_net_authenticated_identity_v1);
    retain!(acacia_net::ffi::acacia_net_quic_listen_authenticated_v1);
    retain!(acacia_net::ffi::acacia_net_quic_host_authenticated_v1);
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
