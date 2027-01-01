//! Wwise parity: a proof for each verdict of the gap study, as a Wwise project
//! would use the feature, played through the runtime API a game calls and
//! checked on rendered PCM and state.
//!
//! Each line gives the verdict, the plan item that answered it, and its proof:
//! a scenario in this module, or an existing test, by its file under
//! `src/tests`, that already plays that scenario at that level. "Differs" says
//! where Acacia still does something other than Wwise, and what covers the use
//! case instead.
//!
//! # Events and containers
//!
//! - PARTIAL, event actions. No plan item, so still partial. `events`: a Set
//!   Switch action and a delayed Set Game Parameter action. Differs:
//!   `EventCommand` has no Set State, Post Trigger, Seek or music action, so
//!   game code calls `set_audio_state` and `post_trigger`; Set Switch reaches
//!   the instances of one event asset, not a game object.
//! - EXISTS, playing ID control. `event/runtime.rs`:
//!   `pause_freezes_timeline_and_resume_continues_from_it`;
//!   `event/runtime/modulation.rs`:
//!   `key_off_releases_from_the_current_level_and_replacement_keeps_the_gate_closed`.
//! - EXISTS, Random Container. `event/selection.rs`; `event/runtime.rs`:
//!   `sequential_multi_keeps_selection_between_instances`; the Random
//!   Containers over events in `events`.
//! - PARTIAL, Sequence Container. R12. `event/runtime/container/sequence.rs`:
//!   `a_continuous_sequence_starts_each_entry_on_its_exact_sample_for_each_pass`,
//!   `step_mode_plays_the_next_entry_on_each_start_and_wraps_at_the_end`,
//!   `an_item_crossfade_overlaps_on_exact_samples`.
//! - PARTIAL, Blend Container. R13. `event/runtime/container/blend.rs`:
//!   `a_parameter_sweep_gives_the_expected_layer_gain_ratios`.
//! - MISSING, Switch Container. R10. `event/runtime/container/switch.rs`:
//!   `the_label_selects_the_child`,
//!   `a_reselect_crossfades_old_and_new_child_on_one_timeline`; the footstep
//!   Switch in `events`.
//! - MISSING, nesting. R11. `event/runtime/container/nesting.rs`:
//!   `random_over_sequence_over_blend_renders`; a Switch over Random
//!   Containers over sounds in `events`.
//!
//! # Game Syncs
//!
//! - PARTIAL, RTPC. R01 local override of a global, R03 curve shapes, R04
//!   bus automation. `game_syncs`: a game object RTPC on an S-curve that one
//!   object overrides and the other takes from the global value, and a global
//!   RTPC on the bus volume. `event/sync/curve_shapes.rs`:
//!   `an_event_renders_gain_along_its_shape`; `event/sync/bus_bindings.rs`:
//!   `rendered_gain_follows_the_parameter_with_no_event_playing`. Differs: a
//!   bus RTPC reads a global value only, never a game object's.
//! - MISSING, game object scope. R01. `game_syncs`: two game objects play one
//!   event and keep their own Switch and RTPC, and a released object falls
//!   back to the global values. Differs: events and the bus table declare the
//!   game syncs, so a game object takes a value for a name once an event that
//!   declares it has been created, where Wwise knows every game sync of the
//!   project up front.
//! - MISSING, Switch. R10 with R01. `game_syncs`: a game object Switch moves
//!   that object's Switch Container alone. Differs: a Switch is a labeled
//!   parameter.
//! - PARTIAL, State. R02. `event/sync/state_groups.rs`:
//!   `only_the_requested_state_stays_active`,
//!   `rendered_pcm_follows_the_transition`. Differs: a State sets the mix
//!   through a snapshot, not voice properties, and no Switch Container reads a
//!   State.
//! - MISSING, Trigger. R43. Proved under Interactive Music, where a Trigger
//!   plays a stinger.
//!
//! # Interactive Music
//!
//! - EXISTS, global grid. `event/runtime.rs`:
//!   `quantized_event_waits_until_the_beat_sample`.
//! - MISSING, per-segment tempo. R40. `music`: a 90 bpm segment leaves on its
//!   own bar and a stinger takes the beat of the 120 bpm one after it;
//!   `event/runtime/music/tempo.rs`:
//!   `quantized_transition_lands_on_the_local_beat_sample_at_any_block_size`.
//! - PARTIAL, cues. R41. `event/runtime/music/jump.rs`:
//!   `exit_cue_hands_over_on_its_sample_at_any_block_size`;
//!   `event/runtime/music/switch.rs`:
//!   `each_rule_fires_on_the_sample_of_its_sync_point`, which also leaves on
//!   a named cue.
//! - PARTIAL, transition matrix. R41 and R44. `music`: a rule moves from one
//!   segment event to another; `event/runtime/music/switch.rs`:
//!   `each_rule_fires_on_the_sample_of_its_sync_point`,
//!   `a_move_follows_the_rule_that_wins`; `event/runtime/music/jump_bridge.rs`:
//!   `a_bridge_plays_the_instrument_from_the_exit_cue_up_to_the_destination`.
//! - MISSING, Music Playlist, Music Switch Container and stingers. R42, R44
//!   and R43. `music`: a Music Switch on a global Switch and a stinger played
//!   by a Trigger; `event/runtime/music/playlist.rs`:
//!   `sequences_follow_their_loop_counts`,
//!   `random_groups_pick_by_weight_once_per_pass`;
//!   `event/runtime/music/trigger.rs`:
//!   `a_stinger_lands_on_its_sync_at_any_block_size`,
//!   `a_stinger_will_not_repeat_inside_its_dont_repeat_time`. Differs: a
//!   Music Switch reads a Switch, global or on a game object, where a Wwise
//!   score mostly follows a State, and a Trigger is posted to one music event,
//!   not to a game object.
//!
//! # Mix
//!
//! - EXISTS, buses, sends, VCA and loudness. `voice_routing.rs`:
//!   `voice_sends_keep_effects_and_spatial_gain_on_both_sides_of_the_volume_fader`;
//!   `mixer/graph.rs`: `vca_fade_advances_once_per_frame_across_all_member_buses`;
//!   `mixer/loudness.rs`: `the_loudness_of_a_playing_voice_reaches_the_game`.
//! - EXISTS, auto-ducking. `mixer/graph.rs`:
//!   `sidechain_reads_key_post_fader_rms_before_processing_ducked_bus`;
//!   `event/runtime/ducking.rs`:
//!   `age_ducking_compounds_then_recovers_with_independent_sample_ramps`.
//!   Differs: the ducked bus names its key bus, where a Wwise bus lists the
//!   buses it ducks.
//! - PARTIAL, meter to RTPC. R05. `event/sync/bus_meters.rs`:
//!   `a_known_tone_drives_the_expected_value`,
//!   `a_binding_follows_the_meter_in_the_same_frame`. Differs: a meter writes a
//!   global parameter only.
//! - MISSING, HDR. R20. `mix`: an explosion moves the window of the SFX bus and
//!   lowers the ambience under it, which comes back on the release;
//!   `mixer/hdr.rs`: `hdr_window_reads_the_loudest_voice_and_not_the_sum`.
//!
//! # Voices
//!
//! - EXISTS, Playback Limit. `event/runtime/concurrency.rs`:
//!   `oldest_uses_admission_order_and_quietest_refreshes_live_volume`,
//!   `owner_limits_and_cooldowns_use_the_dsp_clock_even_after_stop_and_release`.
//! - PARTIAL, virtual voices. R21. `voices`: an RTPC takes a sound under its
//!   volume threshold, it goes virtual with its event still playing, and it
//!   comes back from its elapsed time behind a ramp;
//!   `mixer/virtualization/behaviors.rs`:
//!   `play_from_beginning_holds_its_position_away_and_returns_to_the_start`,
//!   `kill_ends_a_voice_under_its_threshold_with_slots_spare`;
//!   `event/voice_virtualization.rs`:
//!   `kill_ends_the_event_when_its_only_voice_loses_its_slot`.
//! - MISSING, multi-position. R36. `plugin/emitters.rs`, with `dimension-3d`:
//!   `a_multi_source_component_sounds_like_a_source_at_every_position`.
//!
//! # Spatial
//!
//! - MISSING, Rooms, Portals, diffraction, transmission and Reflect. R30,
//!   R31, R32 and R35. `spatial`, with `dimension-3d`: a radio in a hall heard
//!   from the kitchen through the open door, through the brick wall of a bank
//!   material once the door shuts, and through the door again once it opens;
//!   `plugin/rooms.rs`:
//!   `a_listener_hears_through_an_open_portal_and_closing_it_drops_the_level`,
//!   `a_corner_sounds_from_the_virtual_position_with_the_curve_applied`;
//!   `spatial/room_routes.rs`:
//!   `a_right_angle_gives_ninety_degrees_and_half_obstruction`;
//!   `plugin/reflections.rs`:
//!   `reflections_reach_the_mix_and_turning_them_off_takes_them_away`.
//!   Differs: a room is a sphere or box volume and its wall is one material,
//!   where Wwise builds rooms from geometry with a material per surface.
//! - PARTIAL, occlusion. R32. `geometry_transmission.rs`, with a physics
//!   feature: `two_materials_differ_in_filter`; `plugin/geometry_surfaces.rs`:
//!   `two_surfaces_accumulate`.
//! - PARTIAL, Reverb Zones. R30. `plugin/rooms.rs`:
//!   `a_room_owns_one_reverb_zone_that_follows_it`,
//!   `a_listener_in_a_room_sends_to_the_room_reverb_bus`. Differs: a room's
//!   zone is its own volume with no Transition Region Width, and reverb
//!   follows the room of the listener, not of the emitter.
//! - PARTIAL, ambisonics. R61. `output_soundfield/playback.rs`:
//!   `a_higher_order_clip_renders_on_the_speaker_of_its_direction_at_any_block_size`;
//!   `output_soundfield.rs`:
//!   `harmonics_obey_the_addition_theorem_through_fifth_order`.
//! - EXISTS, HRTF, attenuation, Doppler and 8 listeners.
//!   `spatial/surround_render.rs`:
//!   `wider_hrtf_outputs_match_stereo_ears_and_keep_the_complete_tail`;
//!   `integration/part1.rs`: `spatial_attenuation_and_pan_end_to_end`;
//!   `spatial/listener_render.rs`:
//!   `doppler_uses_the_dominant_audible_listener_instead_of_averaging_velocities`;
//!   `spatial/listeners.rs`:
//!   `eight_listener_selection_and_gain_evaluation_allocate_nothing`.
//! - MISSING, Audio Objects and secondary outputs. R62 and R60.
//!   `output_objects.rs`, with `dimension-3d`:
//!   `over_budget_voices_fold_through_the_fallback_by_priority_and_then_age`;
//!   `output_secondary.rs`: `offline_renders_the_main_and_the_secondary_output`,
//!   `device_loss_on_a_secondary_keeps_the_main_running`. Differs: by Decision
//!   4 no object reaches an OS endpoint, so only the fallback is proved.
//!
//! # Plug-ins
//!
//! - EXISTS, the built-in effects and the native plug-in API.
//!   `command_capture/effects.rs`:
//!   `command_capture_replay_rebuilds_every_builtin_voice_effect_and_parameter_edits`,
//!   `bus_presets_capture_and_replay_effects_sends_modulation_and_removal`;
//!   `processor/plugin.rs`:
//!   `plugin_unload_refuses_factory_leases_and_instances_and_reloads_without_leaks`.
//! - PARTIAL, Mastering Suite. R70. `plugins`: a chain on the music bus lifts
//!   the sixth EQ band and trims the fourth dynamics band as authored;
//!   `effects/band_growth/response.rs`:
//!   `each_eq_band_matches_its_peaking_response_alone_and_together`,
//!   `four_bands_sum_flat_and_follow_their_crossovers`. Differs: the suite is
//!   a chain of `Eq`, `MultibandDynamics` and `Limiter`, not one effect.
//! - PARTIAL, Expander. R70. `plugins`: a quiet hum on the ambience bus falls
//!   by the lower ratio and a loud one passes; `effects/band_growth/response.rs`:
//!   `lower_ratio_below_one_expands_by_measurement`. Differs: expansion is a
//!   dynamics band's lower ratio below one, not an effect of its own.
//! - MISSING, Harmonizer. R71. `plugins`: an octave up on the music bus with
//!   none of the melody left dry; `effects/harmonizer.rs`:
//!   `each_voice_alone_sounds_at_its_transposition`.
//! - MISSING, SoundSeed Air. R72. `plugins`: wind the game speeds up gets
//!   louder by the authored amount; `source_graph_wind.rs`:
//!   `the_level_follows_the_speed_pin_by_the_authored_amount`. Differs: wind is
//!   a source graph node, not a source plug-in.
//! - MISSING, Motion. R63. `output_haptics.rs`:
//!   `a_known_bus_level_reaches_the_provider_scaled_by_each_gain`. Differs: a
//!   haptic bus drives the motors through a provider, not a Motion source.
//! - MISSING, SoundSeed Impact. R73. `plugins`: a strike rings from its sample
//!   at its mode and decays as authored; `source_graph_modal.rs`:
//!   `each_mode_rings_at_its_authored_frequency_gain_and_decay`. Differs: the
//!   modal bank is a source graph node with authored or material modes.
//!
//! # Banks and tooling
//!
//! - EXISTS, audio memory, streaming and External Sources. `memory.rs`:
//!   `total_and_category_limits_reject_without_consuming_headroom`;
//!   `acacia-audio-import`, in `tests/audio_importer/mod.rs`:
//!   `import_wav_settings_force_streaming`; `event/runtime.rs`:
//!   `programmer_requests_once_then_plays_the_supplied_clip`.
//! - PARTIAL, SoundBanks. A25. `banks.rs`:
//!   `banks_count_shared_allocations_until_the_last_owner_is_released`;
//!   `banks/residency.rs`:
//!   `leases_protect_entries_and_defer_unload_until_the_last_release`. Differs:
//!   a bank is a content group, with no Auto-Defined bank per event.
//! - MISSING, conversion ShareSets. R50. `acacia-audio-import`, in
//!   `tests/audio_importer/conversion.rs`:
//!   `every_encodable_profile_decodes_through_the_runtime`,
//!   `a_failed_conversion_keeps_the_previous_artifact`.
//! - MISSING, stream prefetch. R51. `stream/prefetch.rs`:
//!   `a_prefetched_voice_plays_through_a_throttled_decoder_without_starving`.
//! - MISSING, localization. R52. `banks`: each language of a line plays from a
//!   bank of its own; `event/runtime/language.rs`:
//!   `one_event_plays_the_pcm_of_the_current_language`.
//! - MISSING, Dynamic Dialogue. R53. `banks`: the arguments pick the hero's
//!   line or the fallback; `event/runtime/container/dialogue.rs`:
//!   `the_most_specific_entry_plays_whatever_the_list_order`. Differs: the
//!   arguments are labeled parameters of the event.
//! - PARTIAL, profiler. A27, A28 and A29 add the missing UI. Its data, from
//!   `inspection.rs`:
//!   `inspection_owns_values_preserves_effect_order_and_does_not_send_commands`;
//!   `acacia-audio-editor`, in `tests/live/views/profiler.rs`:
//!   `what_it_shows_is_what_the_game_reported`. Its replay, from
//!   `command_capture/pcm.rs`:
//!   `command_capture_replays_voice_and_bus_pcm_pressure_timestamps_and_retirement`;
//!   `tests/live/views/recording.rs`:
//!   `a_whole_capture_replays_what_the_game_played`. Its transport, from
//!   `live_update.rs`:
//!   `live_update_authentication_runtime_identity_and_queue_errors_preserve_controls`;
//!   `tests/remote.rs`:
//!   `a_game_that_restarts_keeps_what_was_played_and_is_sent_nothing_again`.

use super::*;
use acacia_audio_clock::Quantization;
use acacia_audio_core::AudioEventId;
use acacia_audio_core::clip::AudioClip;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_event_model::AudioEventDefinition;
use acacia_audio_event_model::Instrument;
use acacia_audio_mixer::event::automation::Automation;
use acacia_audio_mixer::event::automation::AutomationTarget;
use acacia_audio_mixer::event::bus_bindings::AudioBusBindings;
use acacia_audio_mixer::event::parameter::AudioEventParameterFlags;
use acacia_audio_mixer::event::parameter::AudioEventParameterInfo;
use acacia_audio_mixer::event::parameter::ParameterKind;

#[path = "parity/banks.rs"]
mod banks;
#[path = "parity/events.rs"]
mod events;
#[path = "parity/game_syncs.rs"]
mod game_syncs;
#[path = "parity/mix.rs"]
mod mix;
#[path = "parity/music.rs"]
mod music;
#[path = "parity/plugins.rs"]
mod plugins;
#[cfg(feature = "dimension-3d")]
#[path = "parity/spatial.rs"]
mod spatial;
#[path = "parity/voices.rs"]
mod voices;

const TONE_FRAMES: usize = 480_000;

/// A constant tone whose level tells it apart in rendered PCM.
fn tone(h: &mut Harness, path: &str, amplitude: f32) {
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(
        &handle,
        AudioClip::buffered(
            vec![amplitude; TONE_FRAMES].into(),
            48_000,
            1,
            TONE_FRAMES as u64,
            TONE_FRAMES as f64 / 48_000.0,
        ),
    );
    h.clips.insert(path.into(), handle);
}

fn named(name: &str, instrument: Instrument) -> AudioEventDefinition {
    let mut data = definition(instrument);
    data.name = name.into();
    data
}

/// Store `data` as the event asset `path`, and hand back what an instance of
/// that asset is created from.
fn asset(h: &mut Harness, path: &str, data: AudioEventDefinition) -> Arc<AudioEventDefinition> {
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, acacia_audio_event_model::AudioEvent::from(data));
    let data = handle.get().unwrap();
    h.definitions.insert(path.into(), handle);
    Arc::clone(acacia_audio_event_model::engine::event_definition(&data))
}

/// An event asset `path` playing a tone of the same name.
fn leaf(h: &mut Harness, path: &str, amplitude: f32) {
    tone(h, path, amplitude);
    asset(h, path, named(path, Instrument::Single { clip: path.into() }));
}

fn begin(h: &mut Harness, data: Arc<AudioEventDefinition>) -> AudioEventId {
    let id = h.events.create(data).unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    id
}

/// One channel of the stereo pan a centred voice of this amplitude renders.
fn gain(amplitude: f32) -> f32 {
    amplitude * std::f32::consts::FRAC_1_SQRT_2
}

/// Every sample of `output` sits at `expected`.
fn level(output: &[f32], expected: f32) {
    for (index, sample) in output.iter().enumerate() {
        assert!(
            (sample - expected).abs() < 1e-5,
            "sample {index}: {sample} != {expected}"
        );
    }
}

fn continuous(name: &str, flags: AudioEventParameterFlags) -> AudioEventParameterInfo {
    AudioEventParameterInfo {
        name: name.into(),
        kind: ParameterKind::Continuous {
            min: 0.0,
            max: 1.0,
            default: 1.0,
        },
        flags,
    }
}

/// A global RTPC, `intensity`, on the SFX bus volume.
fn intensity_on_sfx(h: &mut Harness) {
    let volume = AutomationTarget::BusVolume { bus: "SFX".into() };
    let curve = Automation::new("intensity", volume, vec![(0.0, 0.0), (1.0, 1.0)]).unwrap();
    h.events
        .set_audio_bus_bindings(AudioBusBindings {
            parameters: vec![continuous("intensity", AudioEventParameterFlags::GLOBAL)],
            bindings: vec![curve],
            ..Default::default()
        })
        .unwrap();
}

/// One game frame: game syncs, the event update, then the snapshot blend.
fn frame(h: &mut Harness) {
    h.events.update_game_syncs(&h.audio, &mut h.mixer, |path| {
        h.snapshots
            .get(path)
            .cloned()
            .ok_or_else(|| AudioError::InvalidEvent(path.into()))
    });
    h.tick();
    h.mixer.update_snapshots().unwrap();
}

/// Render `frames` in blocks of `block`, with a game frame after each block.
fn play(h: &mut Harness, frames: usize, block: usize) -> Vec<f32> {
    let mut output = Vec::with_capacity(frames * 2);
    let mut rendered = 0;
    while rendered < frames {
        let next = block.min(frames - rendered);
        output.extend(h.render(next));
        frame(h);
        rendered += next;
    }
    output
}
