//! Audio source settings writes: a missing component or a null argument is
//! refused, the processing defaults round trip, and the deferred writes read
//! through before they flush.

use acacia_audio::{AudioSource2D, AudioSource3D, AudioSourceSettings, VoiceId};
use acacia_audio_ffi::ffi_types::FfiAudioSource;
use acacia_audio_ffi::{
    acacia_audio_source2d_get, acacia_audio_source2d_set, acacia_audio_source3d_get,
    acacia_audio_source3d_set,
};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::script_commands::{
    begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred, flush_core_commands,
};

use super::super::support::{blank_source_data, kept, reset_dispatch_state, source_world};

fn ffi_source_data() -> FfiAudioSource {
    FfiAudioSource {
        bus_id: 2,
        volume: 0.8,
        playback_rate: 1.2,
        tempo: 0.75,
        transpose_semitones: 7.0,
        time_stretch_quality: 0,
        listener_mask: 129,
        listener_blend: 1,
        pan: -0.25,
        min_distance: 4.0,
        max_distance: 40.0,
        falloff_model: 2,
        loop_enabled: 1,
        is_playing: 0,
        cone_enabled: 0,
        cone_inner_angle: 360.0,
        cone_outer_angle: 360.0,
        cone_outer_gain: 1.0,
        occlusion: 0.0,
        obstruction: 0.0,
    }
}

#[test]
fn source_set_missing_component_returns_not_found_for_both_domains() {
    let (mut world, _rx) = source_world();
    enter_world(&mut world, |_| {
        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        let data = ffi_source_data();

        assert_eq!(
            acacia_audio_source3d_set(entity, Some(&data)),
            StatusCode::ComponentNotFound
        );
        assert_eq!(
            acacia_audio_source2d_set(entity, Some(&data)),
            StatusCode::ComponentNotFound
        );
        assert_eq!(
            acacia_audio_source3d_set(entity, None),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "data: null pointer");
        assert_eq!(
            acacia_audio_source2d_get(entity, Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "out: null pointer");
    })
    .expect("no world is bound");
}

#[test]
fn source_processing_round_trips_and_invalid_updates_preserve_defaults() {
    let (mut world, _) = source_world();
    let entity = world.spawn();
    world.add_component(entity, AudioSource2D::default());
    world.add_component(entity, AudioSource3D::default());
    enter_world(&mut world, |_| {
        for is_3d in [false, true] {
            let write = |data: &FfiAudioSource| {
                if is_3d {
                    acacia_audio_source3d_set(entity.into(), Some(data))
                } else {
                    acacia_audio_source2d_set(entity.into(), Some(data))
                }
            };
            let read = || {
                let (status, data) = kept(blank_source_data(), |out| {
                    if is_3d {
                        acacia_audio_source3d_get(entity.into(), out)
                    } else {
                        acacia_audio_source2d_get(entity.into(), out)
                    }
                });
                assert_eq!(status, StatusCode::Ok);
                (
                    data.tempo,
                    data.transpose_semitones,
                    data.time_stretch_quality,
                    data.listener_mask,
                    data.listener_blend,
                )
            };
            assert_eq!(read(), (1.0, 0.0, 1, 255, 0));
            let valid = ffi_source_data();
            assert_eq!(write(&valid), StatusCode::Ok);
            assert_eq!(read(), (0.75, 7.0, 0, 129, 1));
            for invalid in [
                FfiAudioSource {
                    listener_blend: 255,
                    ..valid
                },
                FfiAudioSource {
                    tempo: 0.0,
                    ..valid
                },
                FfiAudioSource {
                    transpose_semitones: f32::NAN,
                    ..valid
                },
                FfiAudioSource {
                    time_stretch_quality: 255,
                    ..valid
                },
            ] {
                assert_eq!(write(&invalid), StatusCode::InvalidArgument);
                assert_eq!(read(), (0.75, 7.0, 0, 129, 1));
            }
        }
    })
    .expect("no world is bound");
}

#[test]
fn deferred_source3d_set_reads_through_and_flushes() {
    reset_dispatch_state();
    let (mut world, _rx) = source_world();
    enter_world(&mut world, |scope| {
        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        let source = AudioSource3D {
            settings: AudioSourceSettings {
                volume: 0.2,
                instances: vec![VoiceId(3)],
                ..AudioSourceSettings::default()
            },
        };
        scope.with_mut(|world| world.add_component(e, source));

        enter_deferred();
        begin_script_overlay();

        let data = ffi_source_data();
        assert_eq!(
            acacia_audio_source3d_set(entity, Some(&data)),
            StatusCode::Ok
        );

        let (status, out) = kept(blank_source_data(), |out| {
            acacia_audio_source3d_get(entity, out)
        });
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(out.volume, 0.8);
        assert_eq!((out.listener_mask, out.listener_blend), (129, 1));
        scope.with_mut(|world| {
            assert_eq!(world.get_component::<AudioSource3D>(e).unwrap().volume, 0.2)
        });

        end_script_overlay();
        exit_deferred();
        scope.with_mut(flush_core_commands);

        scope.with_mut(|world| {
            let flushed = world.get_component::<AudioSource3D>(e).unwrap();
            assert_eq!(flushed.volume, 0.8);
            assert_eq!(
                flushed.listeners,
                acacia_audio::ListenerSelection {
                    mask: 129,
                    blend: acacia_audio::ListenerBlend::Weighted
                }
            );
            assert_eq!(flushed.instances, vec![VoiceId(3)]);
        });

        reset_dispatch_state();
    })
    .expect("no world is bound");
}

#[test]
fn deferred_source2d_set_reads_through_and_flushes() {
    reset_dispatch_state();
    let (mut world, _rx) = source_world();
    enter_world(&mut world, |scope| {
        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        let source = AudioSource2D {
            settings: AudioSourceSettings {
                volume: 0.25,
                instances: vec![VoiceId(4)],
                ..AudioSourceSettings::default()
            },
        };
        scope.with_mut(|world| world.add_component(e, source));

        enter_deferred();
        begin_script_overlay();

        let data = ffi_source_data();
        assert_eq!(
            acacia_audio_source2d_set(entity, Some(&data)),
            StatusCode::Ok
        );

        let (status, out) = kept(blank_source_data(), |out| {
            acacia_audio_source2d_get(entity, out)
        });
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(out.volume, 0.8);
        scope.with_mut(|world| {
            assert_eq!(
                world.get_component::<AudioSource2D>(e).unwrap().volume,
                0.25
            );
        });

        end_script_overlay();
        exit_deferred();
        scope.with_mut(flush_core_commands);

        scope.with_mut(|world| {
            let flushed = world.get_component::<AudioSource2D>(e).unwrap();
            assert_eq!(flushed.volume, 0.8);
            assert_eq!(flushed.instances, vec![VoiceId(4)]);
        });

        reset_dispatch_state();
    })
    .expect("no world is bound");
}
