use super::support::{
    audio_world_with_queue_capacity, blank_source_data, kept, make_audio_handle, play,
    reset_dispatch_state, source_world, written,
};
use acacia_audio::{AudioCommand, AudioSource2D, AudioSource3D};
use acacia_audio_ffi::ffi_types::{FfiAudioCone, FfiAudioSource};
use acacia_audio_ffi::*;
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::script_commands::{begin_script_overlay, enter_deferred};
use acacia_scripting_core::{FfiVec3, StatusCode};

/// The voice `acacia_audio_play_at` starts for `asset` at `position`.
fn play_at(
    asset: u64,
    position: FfiVec3,
    options: &FfiAudioPlayOptions,
) -> Result<u32, StatusCode> {
    written(|out| {
        // SAFETY: the spatializer name, the markers and the curve are null with zero lengths.
        unsafe {
            acacia_audio_play_at(
                asset,
                position,
                Some(options),
                std::ptr::null(),
                0,
                None,
                std::ptr::null(),
                0,
                None,
                None,
                None,
                std::ptr::null(),
                0,
                out,
            )
        }
    })
}

/// Read listener `index`'s path occlusion of `voice` into the three outputs.
fn read_listener_occlusion(voice: u32, index: u32, outputs: &mut (f32, f32, u8)) -> StatusCode {
    let (occlusion, obstruction, present) = outputs;
    acacia_audio_voice_get_listener_occlusion(
        voice,
        index,
        Out::from(occlusion),
        Out::from(obstruction),
        Out::from(present),
    )
}

#[test]
fn listener_occlusion_ffi_preserves_accepted_values_and_failed_read_outputs() {
    let (mut world, rx) = audio_world_with_queue_capacity(1);
    rx.try_iter().for_each(drop);
    let mut outputs = (99.0, 99.0, 99);
    let voice = enter_world(&mut world, |_| {
        let asset = make_audio_handle();
        let voice = play(asset, None).unwrap();
        assert_eq!(
            acacia_audio_voice_set_listener_occlusion(voice, 7, 1, 0.8, 0.2),
            StatusCode::PoolFull
        );
        assert_eq!(
            read_listener_occlusion(voice, 7, &mut outputs),
            StatusCode::Ok
        );
        assert_eq!(outputs, (0.0, 0.0, 0));
        rx.recv().unwrap();
        assert_eq!(
            acacia_audio_voice_set_listener_occlusion(voice, 7, 1, 0.8, 0.2),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_audio_voice_set_listener_occlusion(voice, 7, 0, 0.0, 0.0),
            StatusCode::PoolFull
        );
        assert_eq!(
            read_listener_occlusion(voice, 7, &mut outputs),
            StatusCode::Ok
        );
        assert_eq!(outputs, (0.8, 0.2, 1));
        let AudioCommand::SetVoiceListenerOcclusion {
            listener,
            occlusion: Some(params),
            ..
        } = rx.recv().unwrap()
        else {
            panic!("path control")
        };
        assert_eq!(
            (listener, params.occlusion, params.obstruction),
            (7, 0.8, 0.2)
        );
        for (index, enabled, amount) in [(8, 0, 0.0), (0, 2, 0.0), (0, 1, f32::NAN), (0, 1, 1.1)] {
            assert_eq!(
                acacia_audio_voice_set_listener_occlusion(voice, index, enabled, amount, 0.0),
                StatusCode::InvalidArgument
            );
        }
        for (id, index) in [(voice, 8), (u32::MAX, 7)] {
            assert_ne!(
                read_listener_occlusion(id, index, &mut outputs),
                StatusCode::Ok
            );
            assert_eq!(outputs, (0.8, 0.2, 1));
        }
        assert_eq!(
            acacia_audio_voice_get_listener_occlusion(
                voice,
                7,
                Out::null(),
                Out::from(&mut outputs.1),
                Out::from(&mut outputs.2),
            ),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_voice_set_listener_occlusion(voice, 7, 0, f32::NAN, f32::NAN),
            StatusCode::Ok
        );
        assert_eq!(
            read_listener_occlusion(voice, 7, &mut outputs),
            StatusCode::Ok
        );
        assert_eq!(outputs, (0.0, 0.0, 0));
        assert!(matches!(
            rx.recv().unwrap(),
            AudioCommand::SetVoiceListenerOcclusion {
                occlusion: None,
                ..
            }
        ));
        acacia_scripting_core::assets::release_asset_handle(asset).unwrap();
        voice
    })
    .expect("no world is bound");
    assert_eq!(
        read_listener_occlusion(voice, 7, &mut outputs),
        StatusCode::InternalError
    );
}

#[test]
fn play_options_and_voice_controls_preserve_spatial_values_and_report_backpressure() {
    let (mut world, rx) = audio_world_with_queue_capacity(1);
    enter_world(&mut world, |_| {
        let asset = make_audio_handle();
        let mut options = FfiAudioPlayOptions {
            flags: (1 << 9) | (1 << 10),
            cone_inner_angle: 30.0,
            cone_outer_angle: 90.0,
            cone_outer_gain: 0.25,
            cone_forward_x: 1.0,
            occlusion: 0.4,
            obstruction: 0.6,
            ..Default::default()
        };
        let position = FfiVec3 {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        };
        let voice = play_at(asset, position, &options).unwrap();
        assert_eq!(
            acacia_audio_voice_set_cone(voice, None),
            StatusCode::PoolFull
        );
        let AudioCommand::PlayVoice { start, .. } = rx.recv().unwrap() else {
            panic!("play command")
        };
        let spatial = start.spatial.unwrap();
        let cone = spatial.cone.unwrap();
        assert_eq!(
            (cone.inner_angle, cone.outer_angle, cone.outer_gain),
            (30.0, 90.0, 0.25)
        );
        assert_eq!(cone.forward, glam::Vec3::X);
        assert_eq!(
            (spatial.occlusion.occlusion, spatial.occlusion.obstruction),
            (0.4, 0.6)
        );
        assert_eq!(acacia_audio_voice_set_cone(voice, None), StatusCode::Ok);
        assert!(matches!(
            rx.recv().unwrap(),
            AudioCommand::SetVoiceCone { cone: None, .. }
        ));
        assert_eq!(
            acacia_audio_voice_set_occlusion(voice, 0.8, 0.2),
            StatusCode::Ok
        );
        let AudioCommand::SetVoiceOcclusion { occlusion, .. } = rx.recv().unwrap() else {
            panic!("occlusion command")
        };
        assert_eq!((occlusion.occlusion, occlusion.obstruction), (0.8, 0.2));
        options.cone_outer_angle = 10.0;
        let origin = FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        assert_eq!(
            play_at(asset, origin, &options),
            Err(StatusCode::InvalidArgument)
        );
        let bad = FfiAudioCone {
            inner_angle: 10.0,
            outer_angle: 20.0,
            outer_gain: 0.0,
            forward_x: 0.0,
            forward_y: 0.0,
            forward_z: 0.0,
        };
        assert_eq!(
            acacia_audio_voice_set_cone(voice, Some(&bad)),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_voice_set_occlusion(voice, 1.1, 0.0),
            StatusCode::InvalidArgument
        );
        assert!(rx.is_empty());
    })
    .expect("no world is bound");
}

#[test]
fn source_play_reads_deferred_spatial_defaults_and_current_transform_in_both_dimensions() {
    for is_3d in [false, true] {
        reset_dispatch_state();
        let (mut world, rx) = source_world();
        let entity = world.spawn();
        let ffi_entity = entity.into();
        world.add_component(entity, AudioSource3D::default());
        world.add_component(entity, AudioSource2D::default());
        world.add_component(
            entity,
            acacia_ecs::GlobalTransform3D {
                rotation: glam::Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
                ..Default::default()
            },
        );
        world.add_component(
            entity,
            acacia_ecs::GlobalTransform2D {
                rotation: -std::f32::consts::FRAC_PI_2,
                ..Default::default()
            },
        );
        enter_world(&mut world, |_| {
            let data = FfiAudioSource {
                bus_id: 0,
                volume: 0.25,
                playback_rate: 1.0,
                tempo: 1.0,
                transpose_semitones: 0.0,
                time_stretch_quality: 1,
                listener_mask: 128,
                listener_blend: 1,
                pan: 0.0,
                min_distance: 1.0,
                max_distance: 10.0,
                falloff_model: 2,
                loop_enabled: 0,
                is_playing: 0,
                cone_enabled: 1,
                cone_inner_angle: 30.0,
                cone_outer_angle: 60.0,
                cone_outer_gain: 0.5,
                occlusion: 0.3,
                obstruction: 0.4,
            };
            enter_deferred();
            begin_script_overlay();
            let asset = make_audio_handle();
            let status = if is_3d {
                acacia_audio_source3d_set(ffi_entity, Some(&data))
            } else {
                acacia_audio_source2d_set(ffi_entity, Some(&data))
            };
            assert_eq!(status, StatusCode::Ok);
            let output = kept(blank_source_data(), |out| {
                if is_3d {
                    acacia_audio_source3d_get(ffi_entity, out)
                } else {
                    acacia_audio_source2d_get(ffi_entity, out)
                }
            });
            assert_eq!(output, (StatusCode::Ok, data));
            let voice = written(|out| {
                // SAFETY: the spatializer name, the markers and the curve are
                // null with zero lengths.
                unsafe {
                    if is_3d {
                        acacia_audio_source3d_play(
                            ffi_entity,
                            asset,
                            None,
                            std::ptr::null(),
                            0,
                            None,
                            std::ptr::null(),
                            0,
                            None,
                            None,
                            None,
                            std::ptr::null(),
                            0,
                            out,
                        )
                    } else {
                        acacia_audio_source2d_play(
                            ffi_entity,
                            asset,
                            None,
                            std::ptr::null(),
                            0,
                            None,
                            std::ptr::null(),
                            0,
                            None,
                            None,
                            None,
                            std::ptr::null(),
                            0,
                            out,
                        )
                    }
                }
            });
            assert!(voice.is_ok());
            let AudioCommand::PlayVoice { start, .. } = rx.recv().unwrap() else {
                panic!("source play command")
            };
            assert_eq!(start.volume, 0.25);
            assert_eq!(
                start.listeners,
                acacia_audio::ListenerSelection {
                    mask: 128,
                    blend: acacia_audio::ListenerBlend::Weighted
                }
            );
            let spatial = start.spatial.unwrap();
            assert!((spatial.cone.unwrap().forward - glam::Vec3::X).length() < 1e-5);
            assert_eq!(spatial.cone.unwrap().inner_angle, 30.0);
            assert_eq!(
                (spatial.occlusion.occlusion, spatial.occlusion.obstruction),
                (0.3, 0.4)
            );
            let invalid = FfiAudioSource {
                cone_outer_gain: f32::NAN,
                ..data
            };
            let status = if is_3d {
                acacia_audio_source3d_set(ffi_entity, Some(&invalid))
            } else {
                acacia_audio_source2d_set(ffi_entity, Some(&invalid))
            };
            assert_eq!(status, StatusCode::InvalidArgument);
            reset_dispatch_state();
        })
        .expect("no world is bound");
    }
}

#[test]
fn custom_attenuation_ffi_copies_points_for_both_dimensions_and_preserves_queue_failure() {
    use acacia_audio::{AttenuationModel, AudioState};
    use acacia_audio_ffi::ffi_types::FfiAudioAttenuationPoint;
    use acacia_scripting_core::FfiVec2;
    for is_3d in [false, true] {
        let (mut world, rx) = audio_world_with_queue_capacity(1);
        rx.try_iter().for_each(drop);
        let memory = world.resource::<AudioState>().memory();
        enter_world(&mut world, |_| {
            let asset = make_audio_handle();
            let mut points = [
                FfiAudioAttenuationPoint {
                    distance: 1.0,
                    gain: 1.0,
                },
                FfiAudioAttenuationPoint {
                    distance: 11.0,
                    gain: 0.25,
                },
            ];
            let options = FfiAudioPlayOptions {
                flags: 1 << 8,
                attenuation_mode: 4,
                attenuation_min_distance: 1.0,
                attenuation_max_distance: 20.0,
                ..Default::default()
            };
            let play = |points: &[FfiAudioAttenuationPoint]| {
                kept(u32::MAX, |out| {
                    // SAFETY: the spatializer name and the markers are null
                    // with zero lengths, and `points` is live for its length.
                    unsafe {
                        if is_3d {
                            acacia_audio_play_at(
                                asset,
                                FfiVec3 {
                                    x: 0.0,
                                    y: 0.0,
                                    z: 6.0,
                                },
                                Some(&options),
                                std::ptr::null(),
                                0,
                                None,
                                std::ptr::null(),
                                0,
                                None,
                                None,
                                None,
                                points.as_ptr(),
                                points.len() as u32,
                                out,
                            )
                        } else {
                            acacia_audio_play_at_2d(
                                asset,
                                FfiVec2 { x: 0.0, y: 6.0 },
                                Some(&options),
                                std::ptr::null(),
                                0,
                                None,
                                std::ptr::null(),
                                0,
                                None,
                                None,
                                None,
                                points.as_ptr(),
                                points.len() as u32,
                                out,
                            )
                        }
                    }
                })
            };
            assert_eq!(play(&points).0, StatusCode::Ok);
            let admitted = memory.usage(None).reserved_bytes;
            assert_eq!(play(&points), (StatusCode::PoolFull, u32::MAX));
            assert_eq!(memory.usage(None).reserved_bytes, admitted);
            points.fill(FfiAudioAttenuationPoint {
                distance: f32::NAN,
                gain: f32::NAN,
            });
            let AudioCommand::PlayVoice { start, .. } = rx.recv().unwrap() else {
                panic!("custom spatial voice")
            };
            let spatial = start.spatial.unwrap();
            assert_eq!((spatial.min_distance, spatial.max_distance), (1.0, 20.0));
            assert_eq!(
                spatial.attenuation_model,
                AttenuationModel::Custom {
                    curve: vec![(1.0, 1.0), (11.0, 0.25)]
                }
            );
            assert_eq!(spatial.attenuation_model.evaluate(6.0, 1.0, 20.0), 0.625);
            assert!(rx.is_empty());
            acacia_scripting_core::assets::release_asset_handle(asset).unwrap();
        })
        .expect("no world is bound");
    }
}
