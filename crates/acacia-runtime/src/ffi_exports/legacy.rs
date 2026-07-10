#[cfg(any(
    feature = "acacia-audio",
    feature = "acacia-render2d",
    feature = "acacia-physics2d",
    feature = "internal-particles",
    feature = "acacia-terrain",
    all(not(target_arch = "wasm32"), feature = "acacia-net")
))]
use super::retain_ffi_symbol;

#[cfg(any(
    feature = "acacia-audio",
    feature = "acacia-render2d",
    feature = "acacia-physics2d",
    feature = "internal-particles",
    feature = "acacia-terrain",
    all(not(target_arch = "wasm32"), feature = "acacia-net")
))]
macro_rules! retain {
    ($symbol:path) => {
        retain_ffi_symbol($symbol as *const () as usize);
    };
}

// Supplement: FFI exports not yet in the API model. Retain these the legacy way
// until the descriptors generate them with the rest of the managed surface.
pub(super) fn retain_legacy_ffi_exports() {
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
    #[cfg(all(not(target_arch = "wasm32"), feature = "acacia-net"))]
    retain_net_exports();
}

#[cfg(feature = "acacia-audio")]
fn retain_audio_exports() {
    retain!(acacia_scripting::ffi::audio::acacia_audio_play);
    retain!(acacia_scripting::ffi::audio::acacia_audio_play_at);
    retain!(acacia_scripting::ffi::audio::acacia_audio_play_at_2d);
    retain!(acacia_scripting::ffi::audio_voice::acacia_audio_voice_set_pan);
    retain!(acacia_scripting::ffi::audio_voice::acacia_audio_voice_get_pan);
    retain!(acacia_scripting::ffi::audio_voice::acacia_audio_voice_get_state);
    retain!(acacia_scripting::ffi::audio_mixer::acacia_audio_mixer_set_bus_paused);
    retain!(acacia_scripting::ffi::audio_mixer::acacia_audio_mixer_get_bus_paused);
    retain!(acacia_scripting::ffi::audio_source::acacia_audio_source3d_add);
    retain!(acacia_scripting::ffi::audio_source::acacia_audio_source3d_play);
    retain!(acacia_scripting::ffi::audio_source::acacia_audio_source3d_set_sound);
    retain!(acacia_scripting::ffi::audio_source::acacia_audio_source3d_clear_sound);
    retain!(acacia_scripting::ffi::audio_source::acacia_audio_source3d_has_sound);
    retain!(acacia_scripting::ffi::audio_source::acacia_audio_source3d_pause_all);
    retain!(acacia_scripting::ffi::audio_source::acacia_audio_source3d_resume_all);
    retain!(acacia_scripting::ffi::audio_source::acacia_audio_source2d_add);
    retain!(acacia_scripting::ffi::audio_source::acacia_audio_source2d_play);
    retain!(acacia_scripting::ffi::audio_source::acacia_audio_source2d_set_sound);
    retain!(acacia_scripting::ffi::audio_source::acacia_audio_source2d_clear_sound);
    retain!(acacia_scripting::ffi::audio_source::acacia_audio_source2d_has_sound);
    retain!(acacia_scripting::ffi::audio_source::acacia_audio_source2d_pause_all);
    retain!(acacia_scripting::ffi::audio_source::acacia_audio_source2d_resume_all);
}

#[cfg(feature = "acacia-render2d")]
fn retain_render2d_exports() {
    retain!(acacia_scripting::ffi::sprite_renderer::acacia_render2d_sprite_renderer2d_set_flip_x);
    retain!(acacia_scripting::ffi::sprite_renderer::acacia_render2d_sprite_renderer2d_set_flip_y);
    retain!(acacia_scripting::ffi::sprite_renderer::acacia_render2d_sprite_renderer2d_get_flip_x);
    retain!(acacia_scripting::ffi::sprite_renderer::acacia_render2d_sprite_renderer2d_get_flip_y);
    retain!(acacia_scripting::ffi::sprite_renderer::acacia_render2d_sprite_renderer2d_set_visible);
    retain!(acacia_scripting::ffi::sprite_renderer::acacia_render2d_sprite_renderer2d_get_visible);
    retain!(
        acacia_scripting::ffi::sprite_renderer::acacia_render2d_sprite_renderer2d_set_sorting_order
    );
    retain!(
        acacia_scripting::ffi::sprite_renderer::acacia_render2d_sprite_renderer2d_get_sorting_order
    );
}

#[cfg(feature = "acacia-physics2d")]
fn retain_physics2d_exports() {
    retain!(acacia_scripting::ffi::physics2d::acacia_entity_get_layers_2d);
    retain!(acacia_scripting::ffi::physics2d::acacia_entity_set_layers_2d);
    retain!(acacia_scripting::ffi::physics2d::acacia_collision_matrix_2d_get);
    retain!(acacia_scripting::ffi::physics2d::acacia_collision_matrix_2d_set);
    retain!(acacia_scripting::ffi::physics2d::acacia_collision_matrix_2d_enable);
    retain!(acacia_scripting::ffi::physics2d::acacia_collision_matrix_2d_disable);
}

#[cfg(feature = "internal-particles")]
fn retain_particle_exports() {
    retain!(acacia_scripting::ffi::particle_events::acacia_particle_death_events_read);
    retain!(acacia_scripting::ffi::particle_events::acacia_particle_collision_events_read);
}

// Terrain tile content surface. Modeled in `api/terrain.toml` for C# binding
// generation, but the generated `ffi_retain.rs` is stale and does not yet
// cover terrain, so these are pinned here alongside the other hand-retained
// exports to survive the AOT-linked mobile targets.
#[cfg(feature = "acacia-terrain")]
fn retain_terrain_exports() {
    retain!(acacia_scripting::ffi::terrain::acacia_terrain_create_tile);
    retain!(acacia_scripting::ffi::terrain::acacia_terrain_update_tile);
    retain!(acacia_scripting::ffi::terrain::acacia_terrain_write_heights);
    retain!(acacia_scripting::ffi::terrain::acacia_terrain_read_heights);
    retain!(acacia_scripting::ffi::terrain::acacia_terrain_release_tile);
    retain!(acacia_scripting::ffi::terrain::acacia_terrain_get_tile_state);
}

#[cfg(all(not(target_arch = "wasm32"), feature = "acacia-net"))]
fn retain_net_exports() {
    retain!(acacia_net::ffi::acacia_net_message_type_id_from_path);
    retain!(acacia_net::ffi::acacia_net_listen);
    retain!(acacia_net::ffi::acacia_net_connect);
    retain!(acacia_net::ffi::acacia_net_stop);
    retain!(acacia_net::ffi::acacia_net_session_status);
    retain!(acacia_net::ffi::acacia_net_quic_listen_with_identity);
    retain!(acacia_net::ffi::acacia_net_quic_host_with_identity);
    retain!(acacia_net::ffi::acacia_net_quic_connect_webpki);
    retain!(acacia_net::ffi::acacia_net_quic_connect_custom_roots);
    retain!(acacia_net::ffi::acacia_net_quic_connect_pinned_certificate);
    retain!(acacia_net::ffi::acacia_net_quic_generate_local_development_identity);
    retain!(acacia_net::ffi::acacia_net_standalone_create_quic_server);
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
