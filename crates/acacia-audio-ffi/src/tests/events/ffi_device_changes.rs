use std::ptr::null_mut;

use crate::ffi_types::{FfiAudioDeviceInfo, FfiAudioDeviceListChange, FfiAudioNotice};
use acacia_ecs::World;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::ffi::world_ptr::enter_world;

use crate::events::device_changes::acacia_audio_device_change_get;
use crate::events::device_changes::acacia_audio_device_change_get_device;
use crate::events::device_changes::acacia_audio_device_change_get_device_text;
use crate::events::notices::acacia_audio_poll_notices;
use acacia_audio_device::AudioNotice;
use acacia_audio_event::AudioEvents;
use acacia_audio_io::{AudioDeviceInfo, AudioDeviceKind, AudioDeviceListChange};

fn empty_notice() -> FfiAudioNotice {
    FfiAudioNotice {
        input_session: 0,
        kind: 0,
        instance: 0,
        index: 0,
        bar: 0,
        beat: 0.0,
        dsp_sample: 0,
        sample_rate: 0,
        position: 0.0,
    }
}

fn empty_change() -> FfiAudioDeviceListChange {
    FfiAudioDeviceListChange {
        previous_generation: 0,
        generation: 0,
        previous_count: 0,
        current_count: 0,
    }
}

fn empty_info() -> FfiAudioDeviceInfo {
    FfiAudioDeviceInfo {
        kind: 0,
        is_default: 0,
        channels: 0,
        sample_rate: 0,
        backend: 0,
    }
}

#[test]
fn a_notice_batch_keeps_distinct_device_observations_until_the_next_poll() {
    let device = AudioDeviceInfo {
        backend: acacia_audio_mixer::backend::AudioBackend::CoreAudio,
        id: "core:duplex".into(),
        name: "Mikrofon ü".into(),
        kind: AudioDeviceKind::Input,
        is_default: true,
        channels: Some(1),
        sample_rate: Some(48_000),
    };
    let change = AudioDeviceListChange {
        previous_generation: 3,
        generation: 7,
        previous: vec![device.clone()].into(),
        current: Vec::new().into(),
    };
    let mut world = World::new();
    let (sender, _receiver) = crossbeam_channel::bounded(1);
    let audio = acacia_audio_device::AudioState::new(
        sender,
        &acacia_audio_mixer::config::AudioConfig::default(),
    );
    let mut events = AudioEvents::new(&audio, 512, 0x6163_6163_6961).unwrap();
    events.push_managed_notice(AudioNotice::DeviceListChanged(change));
    events.push_managed_notice(AudioNotice::DeviceListChanged(AudioDeviceListChange {
        previous_generation: 7,
        generation: 8,
        previous: Vec::new().into(),
        current: vec![device].into(),
    }));
    world.insert_resource(events);
    enter_world(&mut world, |_| {
        let mut notices = [empty_notice(); 2];
        // SAFETY: `notices` holds 2 writable notices.
        let count = unsafe { acacia_audio_poll_notices(notices.as_mut_ptr(), 2) };
        assert_eq!(count, 2);
        for (index, notice) in notices.into_iter().enumerate() {
            assert_eq!((notice.kind, notice.index), (6, index as u32));
        }
        let mut metadata = empty_change();
        assert_eq!(
            acacia_audio_device_change_get(0, Out::from(&mut metadata)),
            StatusCode::Ok
        );
        assert_eq!((metadata.previous_generation, metadata.generation), (3, 7));
        assert_eq!((metadata.previous_count, metadata.current_count), (1, 0));
        let mut info = empty_info();
        assert_eq!(
            acacia_audio_device_change_get_device(1, 1, 0, Out::from(&mut info)),
            StatusCode::Ok
        );
        assert_eq!(
            (info.kind, info.is_default, info.channels, info.sample_rate),
            (0, 1, 1, 48_000)
        );
        // SAFETY: a null buffer with zero capacity asks only for the length.
        let length =
            unsafe { acacia_audio_device_change_get_device_text(0, 0, 0, 1, null_mut(), 0) };
        let mut name = vec![0; length as usize];
        // SAFETY: `name` is writable for the `length` bytes passed with it.
        let written = unsafe {
            acacia_audio_device_change_get_device_text(0, 0, 0, 1, name.as_mut_ptr(), length)
        };
        assert_eq!(written, length);
        assert_eq!(String::from_utf8(name).unwrap(), "Mikrofon ü");
        let mut empty = empty_info();
        assert_eq!(
            acacia_audio_device_change_get_device(0, 1, 0, Out::from(&mut empty)),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_device_change_get_device(0, 2, 0, Out::from(&mut empty)),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            // SAFETY: a null buffer with zero capacity asks only for the length.
            unsafe { acacia_audio_device_change_get_device_text(0, 0, 0, 2, null_mut(), 0) },
            -1
        );
        assert_eq!(
            acacia_audio_device_change_get(0, Out::null()),
            StatusCode::InvalidArgument
        );

        let mut result = empty_change();
        // SAFETY: zero capacity writes nothing through the null pointer.
        assert_eq!(unsafe { acacia_audio_poll_notices(null_mut(), 0) }, 0);
        assert_eq!(
            acacia_audio_device_change_get(0, Out::from(&mut result)),
            StatusCode::Ok
        );
        let mut notice = empty_notice();
        // SAFETY: `notice` is one writable notice.
        assert_eq!(unsafe { acacia_audio_poll_notices(&mut notice, 1) }, 0);
        assert_eq!(
            acacia_audio_device_change_get(0, Out::from(&mut result)),
            StatusCode::InvalidArgument
        );
    })
    .expect("no world is bound");
    let mut result = empty_change();
    assert_eq!(
        acacia_audio_device_change_get(0, Out::from(&mut result)),
        StatusCode::InvalidArgument
    );
}
