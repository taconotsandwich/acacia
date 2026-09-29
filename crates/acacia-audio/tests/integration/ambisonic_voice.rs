use acacia_audio::ffi::*;
use acacia_audio::{AudioClip, AudioCommand};
use acacia_core::AssetId;
use acacia_loader::handle::{Handle, UntypedHandle};
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::assets::alloc_asset_handle;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::{FfiAudioAmbisonicOptions, StatusCode};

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
    // SAFETY: the spatializer name and the markers are null with zero lengths.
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
            out,
        )
    }
}

/// Read a voice's soundfield settings into `copied` and `present`.
fn options(voice: u32, copied: &mut FfiAudioAmbisonicOptions, present: &mut u8) -> StatusCode {
    acacia_audio_voice_get_ambisonic_options(voice, Out::from(copied), Out::from(present))
}

#[test]
fn ambisonic_ffi_copies_normalizes_and_rolls_back_rejected_controls() {
    let (mut world, rx) = audio_world_with_queue_capacity(1);
    rx.try_iter().for_each(drop);
    let asset = Handle::<AudioClip>::new(AssetId::new());
    asset.set_loading();
    assert!(asset.set_loaded(AudioClip::buffered(
        vec![0.0; 128].into(),
        48_000,
        4,
        32,
        0.0
    )));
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
    assert_eq!(
        options(voice, &mut copied, &mut present),
        StatusCode::InternalError
    );
}

#[test]
fn ambisonic_ffi_rejects_invalid_formats_or_rotations_before_starting() {
    let (mut world, rx) = audio_world();
    rx.try_iter().for_each(drop);
    enter_world(&mut world, |_| {
        let stereo = make_audio_handle();
        for field in [
            field(),
            FfiAudioAmbisonicOptions {
                format: 2,
                ..field()
            },
            FfiAudioAmbisonicOptions {
                space: 2,
                ..field()
            },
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
