use acacia_audio::{AudioClip, AudioCommand};
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_ffi::ffi_types::FfiAudioAmbisonicOptions;
use acacia_audio_ffi::*;
use acacia_core::AssetId;
use acacia_core::engine::ToGlam;
use acacia_ffi_abi::Out;
use acacia_loader::handle::{Handle, UntypedHandle};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::assets::alloc_asset_handle;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;

use super::support::{audio_world, audio_world_with_queue_capacity, kept, make_audio_handle};

fn field() -> FfiAudioAmbisonicOptions {
    FfiAudioAmbisonicOptions {
        format: 1,
        space: 1,
        rotation_x: 0.0,
        rotation_y: 0.0,
        rotation_z: 0.0,
        rotation_w: 2.0,
    }
}

/// Start `asset` as a soundfield with the settings `field`.
fn play(asset: u64, field: &FfiAudioAmbisonicOptions, out: Out<'_, u32>) -> StatusCode {
    // SAFETY: the spatializer name, the markers and the curve are null with zero lengths.
    unsafe {
        acacia_audio_play(
            asset,
            None,
            std::ptr::null(),
            0,
            None,
            std::ptr::null(),
            0,
            None,
            None,
            Some(field),
            std::ptr::null(),
            0,
            out,
        )
    }
}

/// Read a voice's soundfield settings into `copied` and `present`.
fn options(voice: u32, copied: &mut FfiAudioAmbisonicOptions, present: &mut u8) -> StatusCode {
    acacia_audio_voice_get_ambisonic_options(voice, Out::from(copied), Out::from(present))
}

#[test]
fn ambisonic_source_ffi_composes_entity_rotation_with_live_voice_offsets() {
    use acacia_audio::{
        Audio, AudioAmbisonicFormat, AudioMixerSettings, AudioSource2D, AudioSource3D, engine::AudioState,
    };
    use acacia_audio_mixer::mixer::state::MixerEngine;
    use acacia_ecs::WorldTransform3D;
    use glam::{Quat, Vec3};
    for dimension in [2, 3] {
        let (mut world, rx) = super::support::source_world();
        let entity = world.spawn();
        let rotation = if dimension == 3 {
            Quat::from_rotation_y(std::f32::consts::FRAC_PI_2)
        } else {
            Quat::from_rotation_z(std::f32::consts::PI)
        };
        if dimension == 3 {
            world.add_component(entity, AudioSource3D::default());
            world.add_component(
                entity,
                acacia_ecs::engine::world_transform_3d(Vec3::ZERO, rotation, Vec3::ONE),
            );
        } else {
            world.add_component(entity, AudioSource2D::default());
            world.add_component(
                entity,
                acacia_ecs::engine::world_transform_2d(glam::Vec2::ZERO, std::f32::consts::PI, glam::Vec2::ONE),
            );
        }
        let frame = if dimension == 3 {
            [1.0, 0.0, 0.0, 1.0]
        } else {
            [1.0, 1.0, 0.0, 0.0]
        };
        let asset = Handle::<AudioClip>::new(AssetId::new());
        acacia_loader::engine::handle_set_loading(&asset);
        assert!(acacia_loader::engine::handle_set_loaded(
            &asset,
            AudioClip::buffered(frame.repeat(128).into(), 48_000, 4, 128, 0.0)
                .with_ambisonic_format(Some(AudioAmbisonicFormat::Ambix))
                .unwrap()
                .into(),
        ));
        let handle = alloc_asset_handle(UntypedHandle::from_typed(&asset));
        let mut mixer = MixerEngine::new_from_config(&AudioMixerSettings::default());
        let mut render = |expected: [f32; 2]| {
            for command in rx.try_iter() {
                mixer.apply_command(command).unwrap();
            }
            let mut output = [0.0; 16];
            mixer.render(&mut output, 8, 2, 48_000);
            for frame in output.as_chunks::<2>().0 {
                for (sample, expected) in frame.iter().zip(expected) {
                    assert!((sample - expected).abs() < 1e-5, "{frame:?} != {expected}");
                }
            }
        };
        enter_world(&mut world, |scope| {
            let mut voice = 0;
            // SAFETY: the spatializer name, the markers and the curve are null
            // with zero lengths.
            let status = unsafe {
                if dimension == 3 {
                    acacia_audio_source3d_play(
                        entity.into(),
                        handle,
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
                        Out::from(&mut voice),
                    )
                } else {
                    acacia_audio_source2d_play(
                        entity.into(),
                        handle,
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
                        Out::from(&mut voice),
                    )
                }
            };
            assert_eq!(status, StatusCode::Ok);
            render(if dimension == 3 { [1.0, 0.0] } else { [0.0, 1.0] });
            let inverse = rotation.inverse();
            assert_eq!(
                acacia_audio_voice_set_ambisonic_rotation(voice, inverse.x, inverse.y, inverse.z, inverse.w),
                StatusCode::Ok
            );
            render(if dimension == 3 { [0.5, 0.5] } else { [1.0, 0.0] });
            let mut copied = field();
            let mut present = 0;
            assert_eq!(options(voice, &mut copied, &mut present), StatusCode::Ok);
            assert_eq!(present, 1);
            assert!(
                Quat::from_xyzw(
                    copied.rotation_x,
                    copied.rotation_y,
                    copied.rotation_z,
                    copied.rotation_w
                )
                .abs_diff_eq(inverse, 1e-6)
            );
            if dimension == 3 {
                scope.with_mut(|world| {
                    let mut wt = world.get_component_mut::<WorldTransform3D>(entity).unwrap();
                    *wt = acacia_ecs::engine::world_transform_3d(
                        wt.position().to_glam(),
                        rotation * rotation,
                        wt.scale().to_glam(),
                    );
                });
                let attached_3d = acacia_audio_ffi::ffi_types::FfiAudioPlacement {
                    entity: entity.into(),
                    kind: acacia_audio_ffi::device::placement::PLACEMENT_ATTACHED_3D,
                    ..Default::default()
                };
                assert_eq!(
                    acacia_audio_voice_set_placement(voice, Some(&attached_3d)),
                    StatusCode::Ok
                );
                render([1.0, 0.0]);
                let origin = acacia_audio_ffi::ffi_types::FfiAudioPlacement {
                    kind: acacia_audio_ffi::device::placement::PLACEMENT_AT_3D,
                    ..Default::default()
                };
                assert_eq!(acacia_audio_voice_set_placement(voice, Some(&origin)), StatusCode::Ok);
                render([0.0, 1.0]);
                scope.with_mut(|world| {
                    assert!(
                        AudioState::of(&world.resource::<Audio>())
                            .tracked_audio_sources
                            .is_empty()
                    );
                    let mut wt = world.get_component_mut::<WorldTransform3D>(entity).unwrap();
                    *wt = acacia_ecs::engine::world_transform_3d(
                        Vec3::NAN,
                        wt.rotation().to_glam(),
                        wt.scale().to_glam(),
                    );
                });
                assert_eq!(
                    acacia_audio_voice_set_placement(voice, Some(&attached_3d)),
                    StatusCode::InvalidArgument
                );
                assert!(rx.is_empty());
            }
        })
        .expect("no world is bound");
        acacia_scripting_core::assets::release_asset_handle(handle).unwrap();
    }
}

#[test]
fn ambisonic_ffi_copies_normalizes_and_rolls_back_rejected_controls() {
    let (mut world, rx) = audio_world_with_queue_capacity(1);
    rx.try_iter().for_each(drop);
    let asset = Handle::<AudioClip>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&asset);
    assert!(acacia_loader::engine::handle_set_loaded(
        &asset,
        AudioClip::buffered(vec![0.0; 128].into(), 48_000, 4, 32, 0.0)
    ));
    let handle = alloc_asset_handle(UntypedHandle::from_typed(&asset));
    let mut field = field();
    let mut voice = u32::MAX;
    let mut copied = field;
    let mut present = 0;
    enter_world(&mut world, |_| {
        assert_eq!(play(handle, &field, Out::from(&mut voice)), StatusCode::Ok);
        field.rotation_w = 9.0;
        assert_eq!(options(voice, &mut copied, &mut present), StatusCode::Ok);
        assert_eq!(
            (present, copied.format, copied.space, copied.rotation_w),
            (1, 1, 1, 1.0)
        );
        assert_ne!(copied.rotation_w, field.rotation_w);
        assert_eq!(
            acacia_audio_voice_set_ambisonic_rotation(voice, 0.0, 1.0, 0.0, 0.0),
            StatusCode::PoolFull
        );
        assert_eq!(options(voice, &mut copied, &mut present), StatusCode::Ok);
        assert_eq!(copied.rotation_w, 1.0);
        let AudioCommand::PlayVoice { start, .. } = rx.recv().unwrap() else {
            panic!("buffered start");
        };
        assert!(start.ambisonic.is_some());
        assert_eq!(
            acacia_audio_voice_set_ambisonic_rotation(voice, 0.0, 2.0, 0.0, 0.0),
            StatusCode::Ok
        );
        let AudioCommand::SetAmbisonicRotation { rotation, .. } = rx.recv().unwrap() else {
            panic!("rotation");
        };
        assert_eq!(rotation, glam::Quat::from_xyzw(0.0, 1.0, 0.0, 0.0));
        assert_eq!(options(voice, &mut copied, &mut present), StatusCode::Ok);
        assert_eq!((copied.rotation_y, copied.rotation_w), (1.0, 0.0));
        assert_eq!(
            acacia_audio_voice_set_ambisonic_rotation(voice, 0.0, 0.0, 0.0, 0.0),
            StatusCode::InvalidArgument
        );
        // SAFETY: a null matrix has no gains to read.
        let status = unsafe { acacia_audio_voice_set_mix_matrix(voice, None) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(
            acacia_audio_voice_get_ambisonic_options(voice, Out::null(), Out::from(&mut present)),
            StatusCode::InvalidArgument
        );
        present = 9;
        assert_eq!(
            options(u32::MAX, &mut copied, &mut present),
            StatusCode::InvalidArgument
        );
        assert_eq!((present, copied.rotation_y), (9, 1.0));
    })
    .expect("no world is bound");
    assert!(rx.is_empty());
    assert_eq!(options(voice, &mut copied, &mut present), StatusCode::InternalError);
}

#[test]
fn ambisonic_ffi_rejects_invalid_formats_or_rotations_before_starting() {
    let (mut world, rx) = audio_world();
    rx.try_iter().for_each(drop);
    enter_world(&mut world, |_| {
        let stereo = make_audio_handle();
        for field in [
            field(),
            FfiAudioAmbisonicOptions { format: 2, ..field() },
            FfiAudioAmbisonicOptions { space: 2, ..field() },
            FfiAudioAmbisonicOptions {
                rotation_w: f32::NAN,
                ..field()
            },
        ] {
            assert_eq!(
                kept(123, |out| play(stereo, &field, out)),
                (StatusCode::InvalidArgument, 123)
            );
        }
    })
    .expect("no world is bound");
    assert!(rx.is_empty());
}

#[test]
fn buffered_ffi_assets_copy_pcm_share_metadata_variants_and_select_decoding() {
    use acacia_audio::{AudioAmbisonicFormat, AudioClipData};
    use acacia_scripting_core::assets::{loaded_asset, release_asset_handle};
    let (mut world, rx) = audio_world();
    rx.try_iter().for_each(drop);
    let mut samples = [1.0, 1.0, 0.0, 0.0];
    let mut id = [0; 16];
    let (mut original, mut tagged, mut cleared) = (0, 0, 0);
    let (mut format, mut present, mut voice) = (99, 99, 0);
    // SAFETY: `samples` holds the four readable floats claimed.
    let status = unsafe {
        acacia_audio_clip_buffered(
            samples.as_ptr(),
            4,
            48_000,
            4,
            Out::from(&mut id),
            Out::from(&mut original),
        )
    };
    assert_eq!(status, StatusCode::Ok);
    samples.fill(99.0);
    assert_eq!(
        acacia_audio_clip_with_ambisonic_format(original, 0, Out::from(&mut id), Out::from(&mut tagged)),
        StatusCode::Ok
    );
    assert_eq!(
        acacia_audio_clip_with_ambisonic_format(tagged, -1, Out::from(&mut id), Out::from(&mut cleared)),
        StatusCode::Ok
    );
    assert_eq!(
        acacia_audio_clip_get_ambisonic_format(original, Out::from(&mut format), Out::from(&mut present)),
        StatusCode::Ok
    );
    assert_eq!(present, 0);
    assert_eq!(
        acacia_audio_clip_get_ambisonic_format(tagged, Out::from(&mut format), Out::from(&mut present)),
        StatusCode::Ok
    );
    assert_eq!((format, present), (0, 1));
    let left = loaded_asset::<AudioClip>(original).unwrap();
    let right = loaded_asset::<AudioClip>(tagged).unwrap();
    let (AudioClipData::Buffer(left), AudioClipData::Buffer(right)) = (
        acacia_audio::engine::clip_data(&left),
        acacia_audio::engine::clip_data(&right),
    ) else {
        unreachable!()
    };
    assert!(std::sync::Arc::ptr_eq(left, right));
    assert_eq!(&**left, &[1.0, 1.0, 0.0, 0.0]);
    assert_ne!(&**left, &samples);
    assert_eq!(
        loaded_asset::<AudioClip>(tagged).unwrap().ambisonic_format(),
        Some(AudioAmbisonicFormat::Ambix)
    );
    release_asset_handle(original).unwrap();
    enter_world(&mut world, |_| {
        // SAFETY: the spatializer name, the markers and the curve are null with
        // zero lengths.
        let status = unsafe {
            acacia_audio_play(
                tagged,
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
                Out::from(&mut voice),
            )
        };
        assert_eq!(status, StatusCode::Ok);
    })
    .expect("no world is bound");
    let AudioCommand::PlayVoice { start, .. } = rx.recv().unwrap() else {
        panic!("clip play");
    };
    assert!(start.ambisonic.is_some());
    assert_eq!(
        acacia_audio_clip_get_ambisonic_format(cleared, Out::from(&mut format), Out::from(&mut present)),
        StatusCode::Ok
    );
    assert_eq!(present, 0);
    release_asset_handle(tagged).unwrap();
    release_asset_handle(cleared).unwrap();
}

#[test]
fn invalid_buffered_ffi_inputs_preserve_output_storage() {
    let samples = [0.25; 4];
    let mut id = [99; 16];
    let mut handle = 123;
    for (count, rate, channels) in [(3, 48_000, 2), (4, 0, 4), (4, 48_000, 0), (0, 48_000, 65)] {
        // SAFETY: `samples` holds at least the `count` readable floats claimed.
        let status = unsafe {
            acacia_audio_clip_buffered(
                samples.as_ptr(),
                count,
                rate,
                channels,
                Out::from(&mut id),
                Out::from(&mut handle),
            )
        };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(id, [99; 16]);
        assert_eq!(handle, 123);
    }
    // SAFETY: a null `samples` with a nonzero length is reported before it is
    // read.
    let status = unsafe {
        acacia_audio_clip_buffered(
            std::ptr::null(),
            4,
            48_000,
            4,
            Out::from(&mut id),
            Out::from(&mut handle),
        )
    };
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(peek_last_error(), "samples: null pointer with length 4");
    assert_eq!(id, [99; 16]);
    assert_eq!(handle, 123);
}

#[test]
fn soundfield_playback_and_rotation_cross_the_c_abi() {
    use acacia_scripting_core::assets::release_asset_handle;

    let (mut world, rx) = audio_world();
    rx.try_iter().for_each(drop);
    let asset = Handle::<AudioClip>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&asset);
    assert!(acacia_loader::engine::handle_set_loaded(
        &asset,
        AudioClip::buffered(vec![0.0; 128].into(), 48_000, 4, 32, 0.0)
    ));
    let handle = alloc_asset_handle(UntypedHandle::from_typed(&asset));

    let play_sf = |clip: u64, order: u8, ambisonic: Option<&FfiAudioAmbisonicOptions>, out: Out<'_, u32>| {
        // SAFETY: null slices carry zero lengths.
        unsafe {
            acacia_audio_play_soundfield(
                clip,
                order,
                None,
                std::ptr::null(),
                0,
                None,
                std::ptr::null(),
                0,
                None,
                None,
                ambisonic,
                std::ptr::null(),
                0,
                out,
            )
        }
    };

    let mut voice = u32::MAX;
    enter_world(&mut world, |_| {
        assert_eq!(play_sf(handle, 1, None, Out::null()), StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "out_voice_id: null pointer");

        // Reject invalid orders, channel mismatch, and conflicting options.
        assert_eq!(
            kept(99, |out| play_sf(handle, 0, None, out)),
            (StatusCode::InvalidArgument, 99)
        );
        assert_eq!(
            kept(99, |out| play_sf(handle, 6, None, out)),
            (StatusCode::InvalidArgument, 99)
        );
        assert_eq!(
            kept(99, |out| play_sf(handle, 2, None, out)),
            (StatusCode::InvalidArgument, 99)
        );
        let amb = field();
        assert_eq!(
            kept(99, |out| play_sf(handle, 1, Some(&amb), out)),
            (StatusCode::InvalidArgument, 99)
        );

        assert_eq!(play_sf(handle, 1, None, Out::from(&mut voice)), StatusCode::Ok);
        let AudioCommand::PlayVoice { start, .. } = rx.recv().unwrap() else {
            panic!("expected PlayVoice command");
        };
        assert!(start.mix_matrix.is_some());

        let turn = glam::Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        assert_eq!(
            acacia_audio_rotate_soundfield(voice, 1, turn.x, turn.y, turn.z, turn.w),
            StatusCode::Ok
        );
        let AudioCommand::SetVoiceMixMatrix { matrix, .. } = rx.recv().unwrap() else {
            panic!("expected SetVoiceMixMatrix command");
        };
        assert!(matrix.is_some());

        // Reject invalid rotation order, zero quaternion, and unknown voice.
        assert_eq!(
            acacia_audio_rotate_soundfield(voice, 0, 0.0, 0.0, 0.0, 1.0),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_rotate_soundfield(voice, 1, 0.0, 0.0, 0.0, 0.0),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_rotate_soundfield(u32::MAX, 1, 0.0, 0.0, 0.0, 1.0),
            StatusCode::InvalidArgument
        );
    })
    .expect("no world is bound");
    assert!(rx.is_empty());
    assert_eq!(
        acacia_audio_rotate_soundfield(voice, 1, 0.0, 0.0, 0.0, 1.0),
        StatusCode::InternalError
    );
    release_asset_handle(handle).unwrap();
}
