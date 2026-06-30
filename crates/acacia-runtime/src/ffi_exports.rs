/// Retain the native FFI surface in host binaries that initialize managed
/// Acacia scripts in-process.
pub fn retain_managed_pinvoke_exports() {
    use std::hint::black_box;

    macro_rules! retain {
        ($symbol:path) => {
            black_box($symbol as *const () as usize);
        };
    }

    // Sentinel probed by the managed NativeLibraryResolver to confirm the
    // current process image carries the live FFI surface. Must stay in the
    // dynamic symbol table; see crates/acacia-scripting-core/src/host_marker.rs.
    #[cfg(not(target_arch = "wasm32"))]
    retain!(acacia_scripting::acacia_ffi_main_program_marker);

    // The bulk of the FFI surface is described by the acacia-bindgen API
    // descriptors; retention for it is generated into
    // bindings/output/ffi_retain.rs. Symbol-name based, so it can never drift
    // from the engine's Rust module tree the way this hand-list used to.
    super::retain_generated_ffi_exports();

    // Supplement: FFI exports not (yet) in the API model -- audio, 2D sprite,
    // and networking surfaces. Retain these the legacy way until they are
    // migrated into the descriptors.
    #[cfg(feature = "acacia-audio")]
    {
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
    {
        retain!(
            acacia_scripting::ffi::sprite_renderer::acacia_render2d_sprite_renderer2d_set_flip_x
        );
        retain!(
            acacia_scripting::ffi::sprite_renderer::acacia_render2d_sprite_renderer2d_set_flip_y
        );
        retain!(
            acacia_scripting::ffi::sprite_renderer::acacia_render2d_sprite_renderer2d_get_flip_x
        );
        retain!(
            acacia_scripting::ffi::sprite_renderer::acacia_render2d_sprite_renderer2d_get_flip_y
        );
        retain!(
            acacia_scripting::ffi::sprite_renderer::acacia_render2d_sprite_renderer2d_set_visible
        );
        retain!(
            acacia_scripting::ffi::sprite_renderer::acacia_render2d_sprite_renderer2d_get_visible
        );
        retain!(acacia_scripting::ffi::sprite_renderer::acacia_render2d_sprite_renderer2d_set_sorting_order);
        retain!(acacia_scripting::ffi::sprite_renderer::acacia_render2d_sprite_renderer2d_get_sorting_order);
    }
    #[cfg(feature = "acacia-physics2d")]
    {
        retain!(acacia_physics2d::ffi::acacia_entity_get_layers_2d);
        retain!(acacia_physics2d::ffi::acacia_entity_set_layers_2d);
        retain!(acacia_physics2d::ffi::acacia_collision_matrix_2d_get);
        retain!(acacia_physics2d::ffi::acacia_collision_matrix_2d_set);
        retain!(acacia_physics2d::ffi::acacia_collision_matrix_2d_enable);
        retain!(acacia_physics2d::ffi::acacia_collision_matrix_2d_disable);
    }
    #[cfg(feature = "internal-particles")]
    {
        retain!(acacia_scripting::ffi::particle_events::acacia_particle_death_events_read);
        retain!(acacia_scripting::ffi::particle_events::acacia_particle_collision_events_read);
    }
    // Terrain tile content surface. Modeled in `api/terrain.toml` for C#
    // binding generation, but the generated `ffi_retain.rs` is stale and does
    // not yet cover terrain, so these are pinned here alongside the other
    // hand-supplemented exports to survive the AOT-linked mobile targets.
    #[cfg(feature = "acacia-terrain")]
    {
        retain!(acacia_scripting::ffi::terrain::acacia_terrain_create_tile);
        retain!(acacia_scripting::ffi::terrain::acacia_terrain_update_tile);
        retain!(acacia_scripting::ffi::terrain::acacia_terrain_write_heights);
        retain!(acacia_scripting::ffi::terrain::acacia_terrain_read_heights);
        retain!(acacia_scripting::ffi::terrain::acacia_terrain_release_tile);
        retain!(acacia_scripting::ffi::terrain::acacia_terrain_get_tile_state);
    }
    #[cfg(all(not(target_arch = "wasm32"), feature = "acacia-net"))]
    {
        retain!(acacia_net::ffi::acacia_net_message_type_id_from_path);
        retain!(acacia_net::ffi::acacia_net_listen);
        retain!(acacia_net::ffi::acacia_net_connect);
        retain!(acacia_net::ffi::acacia_net_disconnect);
        retain!(acacia_net::ffi::acacia_net_connections);
        retain!(acacia_net::ffi::acacia_net_register_send);
        retain!(acacia_net::ffi::acacia_net_register_recv);
        retain!(acacia_net::ffi::acacia_net_send_bytes);
        retain!(acacia_net::ffi::acacia_net_broadcast_bytes);
        retain!(acacia_net::ffi::acacia_net_inbox_drain);
        retain!(acacia_net::ffi::acacia_net_inbox_len);
        retain!(acacia_net::ffi::acacia_net_drain_events);
        retain!(acacia_net::ffi::acacia_net_rpc_send);
    }
}
