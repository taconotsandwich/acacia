use super::*;
use crate::conversions::IntoFfi;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_device::Audio;
use acacia_audio_spatial::spatial::listeners::AudioListener;
use acacia_audio_spatial::spatial::listeners::AudioListenerSelection;
use acacia_core::engine::ToScript;
use acacia_ecs::world::World;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;

/// `acacia_audio_get_listeners` into `values` with `count` slots claimed.
fn snapshot(
    values: &mut [FfiAudioListener; acacia_audio_spatial::spatial::listeners::MAX_LISTENERS],
    count: u32,
    present: &mut u8,
) -> StatusCode {
    assert!(count as usize <= values.len());
    // SAFETY: `values` holds eight writable listeners, at least `count`.
    unsafe { acacia_audio_get_listeners(values.as_mut_ptr(), count, Out::from(present)) }
}

#[test]
fn listener_ffi_preserves_slots_on_invalid_input_and_backpressure() {
    let (tx, rx) = crossbeam_channel::bounded(1);
    let mut world = World::new();
    world.insert_resource(AudioState::new(tx, &acacia_audio_mixer::config::AudioMixerSettings::default()).into_audio());
    let input = IntoFfi::into_ffi(
        AudioListener::default()
            .with_position((glam::Vec3::X * 7.0).to_script())
            .with_weight(0.25),
    );
    let mut output = EMPTY;
    let mut present = 0;
    enter_world(&mut world, |_| {
        assert_eq!(acacia_audio_set_listener(7, Some(&input)), StatusCode::Ok);
        assert_eq!(acacia_audio_set_listener(7, None), StatusCode::PoolFull);
        assert_eq!(
            acacia_audio_get_listener(7, Out::from(&mut output), Out::from(&mut present)),
            StatusCode::Ok
        );
        assert_eq!((present, output.position_x, output.weight), (1, 7.0, 0.25));
        rx.recv().unwrap();
        for invalid in [
            FfiAudioListener { enabled: 2, ..input },
            FfiAudioListener { weight: -1.0, ..input },
            FfiAudioListener {
                forward_z: 0.0,
                ..input
            },
            FfiAudioListener {
                position_x: f32::NAN,
                ..input
            },
        ] {
            assert_eq!(
                acacia_audio_set_listener(7, Some(&invalid)),
                StatusCode::InvalidArgument
            );
            assert!(rx.is_empty());
        }
        assert_eq!(acacia_audio_set_listener(8, Some(&input)), StatusCode::InvalidArgument);
        assert_eq!(
            acacia_audio_get_listener(8, Out::from(&mut output), Out::from(&mut present)),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_get_listener(0, Out::null(), Out::from(&mut present)),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "listener: null pointer");
        assert_eq!(
            acacia_audio_get_listener(0, Out::from(&mut output), Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "present: null pointer");
        let mut values = [EMPTY; acacia_audio_spatial::spatial::listeners::MAX_LISTENERS];
        assert_eq!(snapshot(&mut values, 7, &mut present), StatusCode::InvalidArgument);
        // SAFETY: the null pointer is refused before anything is written.
        let status = unsafe { acacia_audio_get_listeners(std::ptr::null_mut(), 8, Out::from(&mut present)) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "listeners: null pointer with length 8");
        assert_eq!(snapshot(&mut values, 8, &mut present), StatusCode::Ok);
        assert_eq!(present, 0x81);
        assert_eq!(values[7].position_x, 7.0);
        assert_eq!(values[1].enabled, 0);
        assert_eq!(acacia_audio_set_listener(7, None), StatusCode::Ok);
        assert_eq!(
            acacia_audio_get_listener(7, Out::from(&mut output), Out::from(&mut present)),
            StatusCode::Ok
        );
        assert_eq!((present, output.position_x, output.enabled), (0, 0.0, 0));
    })
    .expect("no world is bound");
}

#[test]
fn voice_selection_ffi_observes_play_options_queue_failures_and_stopped_handles() {
    use crate::device::options::{FfiAudioPlayOptions, resolve_play_options};
    let resolve = |ffi: &FfiAudioPlayOptions| {
        resolve_play_options(
            Some(ffi),
            &[],
            None,
            &[],
            Default::default(),
            None,
            None,
            &[],
            None,
            false,
            &acacia_audio_core::AudioMemory::default(),
        )
    };
    let (tx, rx) = crossbeam_channel::bounded(1);
    let mut state = AudioState::new(tx, &acacia_audio_mixer::config::AudioMixerSettings::default());
    let mut options = FfiAudioPlayOptions {
        listener_mask: 0x80,
        listener_blend: 1,
        ..Default::default()
    };
    assert_eq!(resolve(&options).unwrap().listeners, AudioListenerSelection::default());
    options.flags = 1 << 17;
    let resolved = resolve(&options).unwrap();
    options.listener_blend = 2;
    assert!(resolve(&options).is_err());
    let clip = acacia_audio_core::AudioClip::buffered(vec![0.5; 64].into(), 48_000, 1, 64, 64.0 / 48_000.0);
    let voice = state.play(&clip, &resolved).unwrap();
    let mut world = World::new();
    world.insert_resource(state.into_audio());
    let (mut mask, mut blend) = (0, 0);
    enter_world(&mut world, |scope| {
        assert_eq!(
            acacia_audio_voice_get_listeners(voice.raw(), Out::from(&mut mask), Out::from(&mut blend)),
            StatusCode::Ok
        );
        assert_eq!((mask, blend), (0x80, 1));
        assert_eq!(
            acacia_audio_voice_set_listeners(voice.raw(), 0, 0),
            StatusCode::PoolFull
        );
        rx.recv().unwrap();
        assert_eq!(
            acacia_audio_voice_set_listeners(voice.raw(), 1, 2),
            StatusCode::InvalidArgument
        );
        assert!(rx.is_empty());
        assert_eq!(acacia_audio_voice_set_listeners(voice.raw(), 0, 0), StatusCode::Ok);
        assert_eq!(
            acacia_audio_voice_get_listeners(voice.raw(), Out::from(&mut mask), Out::from(&mut blend)),
            StatusCode::Ok
        );
        assert_eq!((mask, blend), (0, 0));
        assert_eq!(
            acacia_audio_voice_get_listeners(voice.raw(), Out::null(), Out::from(&mut blend)),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "mask: null pointer");
        rx.recv().unwrap();
        scope.with_mut(|world| {
            AudioState::of_mut(&mut world.resource_mut::<Audio>())
                .stop(voice, acacia_audio_clock::AudioFade::IMMEDIATE)
                .unwrap();
        });
        assert_ne!(acacia_audio_voice_set_listeners(voice.raw(), 1, 0), StatusCode::Ok);
        assert_ne!(
            acacia_audio_voice_get_listeners(voice.raw(), Out::from(&mut mask), Out::from(&mut blend)),
            StatusCode::Ok
        );
    })
    .expect("no world is bound");
}

#[test]
fn listener_ffi_layout_matches_managed_and_web_consumers() {
    use crate::device::options::FfiAudioPlayOptions;
    use std::mem::{offset_of, size_of};
    assert_eq!(size_of::<FfiAudioListener>(), 60);
    assert_eq!(offset_of!(FfiAudioListener, enabled), 56);
    assert_eq!(offset_of!(FfiAudioPlayOptions, listener_mask), 105);
    assert_eq!(offset_of!(FfiAudioPlayOptions, listener_blend), 106);
    assert_eq!(size_of::<FfiAudioPlayOptions>(), 136);
}

#[test]
fn a_zone_filter_reads_back_and_a_refused_one_changes_nothing() {
    let read = |index| {
        let (mut dimension, mut layers) = (0, 0);
        let status = acacia_audio_get_listener_zone_filter(index, Out::from(&mut dimension), Out::from(&mut layers));
        (status, dimension, layers)
    };
    let (tx, _rx) = crossbeam_channel::bounded(2);
    let mut world = World::new();
    world.insert_resource(AudioState::new(tx, &acacia_audio_mixer::config::AudioMixerSettings::default()).into_audio());
    enter_world(&mut world, |_| {
        assert_eq!(acacia_audio_set_listener_zone_filter(3, 0, 0b101), StatusCode::Ok);
        assert_eq!(acacia_audio_set_listener_zone_filter(4, 1, 0b010), StatusCode::Ok);
        assert_ne!(acacia_audio_set_listener_zone_filter(3, 2, 1), StatusCode::Ok);
        assert_ne!(acacia_audio_set_listener_zone_filter(8, 0, 1), StatusCode::Ok);
        assert_eq!(read(3), (StatusCode::Ok, 0, 0b101));
        assert_eq!(read(4), (StatusCode::Ok, 1, 0b010));
        assert_ne!(read(8).0, StatusCode::Ok);
        let mut dimension = 9;
        assert_eq!(
            acacia_audio_get_listener_zone_filter(3, Out::from(&mut dimension), Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!((peek_last_error().as_str(), dimension), ("layers: null pointer", 9));
    })
    .expect("no world is bound");
}
