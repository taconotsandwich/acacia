use std::ptr::null_mut;

use crate::ffi_types::FfiAudioDeviceInfo;
use acacia_ecs::world::World;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::ffi::world_ptr::enter_world;

use crate::device::{
    FFI_ERROR_BOOL, acacia_audio_devices_count, acacia_audio_devices_get,
    acacia_audio_devices_get_generation, acacia_audio_devices_get_id,
    acacia_audio_devices_get_name, acacia_audio_devices_is_watching, acacia_audio_devices_refresh,
    acacia_audio_devices_unwatch, acacia_audio_devices_watch,
};
use acacia_audio_io::{AudioDeviceInfo, AudioDeviceKind, AudioDevices};

fn entry(
    id: &str,
    name: &str,
    kind: AudioDeviceKind,
    is_default: bool,
    channels: Option<u16>,
    sample_rate: Option<u32>,
) -> AudioDeviceInfo {
    AudioDeviceInfo {
        backend: acacia_audio_mixer::backend::AudioBackend::CoreAudio,
        id: id.to_owned(),
        name: name.to_owned(),
        kind,
        is_default,
        channels,
        sample_rate,
    }
}

/// A world whose device list holds a duplex device under one id, both
/// defaults, an unknown format and a name outside ASCII.
fn seeded_world() -> World {
    let devices = AudioDevices::new();
    devices.cache().store(vec![
        entry(
            "core:mic",
            "Built-in Microphone",
            AudioDeviceKind::Input,
            false,
            Some(1),
            Some(48_000),
        ),
        entry(
            "core:duplex",
            "Scarlett 2i2 (ünïcode)",
            AudioDeviceKind::Input,
            true,
            None,
            None,
        ),
        entry(
            "core:duplex",
            "Scarlett 2i2 (ünïcode)",
            AudioDeviceKind::Output,
            false,
            Some(2),
            Some(44_100),
        ),
        entry(
            "core:speakers",
            "Speakers",
            AudioDeviceKind::Output,
            true,
            Some(2),
            Some(48_000),
        ),
    ]);
    let mut world = World::new();
    world.insert_resource(devices);
    world
}

/// The two-call text protocol: the length first, then the bytes.
fn text(read: unsafe extern "C" fn(u32, *mut u8, i32) -> i32, index: u32) -> String {
    // SAFETY: a null buffer with capacity 0 only asks for the length.
    let len = unsafe { read(index, null_mut(), 0) };
    assert!(len >= 0, "text length read failed");
    let mut bytes = vec![0u8; len as usize];
    // SAFETY: `bytes` is writable for the `len` bytes passed with it.
    assert_eq!(unsafe { read(index, bytes.as_mut_ptr(), len) }, len);
    String::from_utf8(bytes).unwrap()
}

fn info(index: u32) -> Result<(u8, u8, u16, u32), StatusCode> {
    let mut out = FfiAudioDeviceInfo {
        kind: 0,
        is_default: 0,
        channels: 0,
        sample_rate: 0,
        backend: 0,
    };
    match acacia_audio_devices_get(index, Out::from(&mut out)) {
        StatusCode::Ok => Ok((out.kind, out.is_default, out.channels, out.sample_rate)),
        status => Err(status),
    }
}

#[test]
fn device_backend_crosses_the_abi_independently_of_its_direction() {
    let mut world = World::new();
    let devices = AudioDevices::new();
    let mut device = entry(
        "webaudio:microphone",
        "Microphone",
        AudioDeviceKind::Input,
        true,
        Some(1),
        Some(48_000),
    );
    device.backend = acacia_audio_mixer::backend::AudioBackend::WebAudio;
    devices.cache().store(vec![device]);
    world.insert_resource(devices);
    enter_world(&mut world, |_| {
        let mut value = FfiAudioDeviceInfo {
            kind: 9,
            is_default: 0,
            channels: 0,
            sample_rate: 0,
            backend: 255,
        };
        assert_eq!(
            acacia_audio_devices_get(0, Out::from(&mut value)),
            StatusCode::Ok
        );
        assert_eq!(
            value.backend,
            acacia_audio_mixer::backend::AudioBackend::WebAudio as u8
        );
        assert_eq!(
            (value.kind, value.channels, value.sample_rate),
            (0, 1, 48_000)
        );
    })
    .expect("no world is bound");
}

#[test]
fn the_list_crosses_by_index_with_kinds_defaults_formats_and_text() {
    let mut world = seeded_world();
    enter_world(&mut world, |scope| {
        assert_eq!(acacia_audio_devices_count(), 4);
        let mut generation = 0u64;
        assert_eq!(
            acacia_audio_devices_get_generation(Out::from(&mut generation)),
            StatusCode::Ok
        );
        assert_eq!(generation, 1);
        assert_eq!(info(0), Ok((0, 0, 1, 48_000)));
        assert_eq!(info(1), Ok((0, 1, 0, 0)));
        assert_eq!(info(2), Ok((1, 0, 2, 44_100)));
        assert_eq!(info(3), Ok((1, 1, 2, 48_000)));
        assert_eq!(text(acacia_audio_devices_get_id, 1), "core:duplex");
        assert_eq!(text(acacia_audio_devices_get_id, 2), "core:duplex");
        assert_eq!(
            text(acacia_audio_devices_get_name, 1),
            "Scarlett 2i2 (ünïcode)"
        );
        assert_eq!(text(acacia_audio_devices_get_name, 3), "Speakers");

        // A short buffer learns the length and stays untouched.
        let mut short = [0xAAu8; 4];
        assert_eq!(
            // SAFETY: `short` is writable for the capacity passed with it.
            unsafe { acacia_audio_devices_get_id(0, short.as_mut_ptr(), short.len() as i32) },
            "core:mic".len() as i32
        );
        assert_eq!(short, [0xAA; 4]);

        // Past the end, and bad pointers or capacities.
        assert_eq!(info(4), Err(StatusCode::InvalidArgument));
        // SAFETY: a null buffer with capacity 0 only asks for the length.
        assert_eq!(unsafe { acacia_audio_devices_get_id(4, null_mut(), 0) }, -1);
        assert_eq!(
            // SAFETY: a null buffer with capacity 0 only asks for the length.
            unsafe { acacia_audio_devices_get_name(4, null_mut(), 0) },
            -1
        );
        assert_eq!(
            acacia_audio_devices_get(0, Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_devices_get_generation(Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            // SAFETY: the export refuses the negative capacity before any write.
            unsafe { acacia_audio_devices_get_id(0, null_mut(), -1) },
            -1
        );

        // The list moves under the script between frames; reads follow it.
        scope.with_mut(|world| {
            world.resource::<AudioDevices>().cache().store(vec![entry(
                "core:mic",
                "Built-in Microphone",
                AudioDeviceKind::Input,
                true,
                None,
                None,
            )]);
        });
        assert_eq!(acacia_audio_devices_count(), 1);
        assert_eq!(info(0), Ok((0, 1, 0, 0)));
        assert_eq!(info(1), Err(StatusCode::InvalidArgument));
        assert_eq!(
            acacia_audio_devices_get_generation(Out::from(&mut generation)),
            StatusCode::Ok
        );
        assert_eq!(generation, 2);
    })
    .expect("no world is bound");
}

#[test]
fn watching_needs_an_interval_and_unwatch_is_idle_without_a_watcher() {
    let mut world = seeded_world();
    enter_world(&mut world, |_| {
        assert_eq!(acacia_audio_devices_is_watching(), 0);
        assert_eq!(acacia_audio_devices_watch(0), StatusCode::InvalidArgument);
        assert_eq!(acacia_audio_devices_is_watching(), 0);
        assert_eq!(acacia_audio_devices_unwatch(), StatusCode::Ok);
        assert_eq!(acacia_audio_devices_is_watching(), 0);
    })
    .expect("no world is bound");
}

/// Real host: the watcher and the refresh both fill the list.
#[test]
#[ignore = "talks to the host audio devices"]
fn watching_and_refreshing_the_host_fill_the_list_through_the_exports() {
    let mut world = World::new();
    world.insert_resource(AudioDevices::new());
    enter_world(&mut world, |_| {
        assert_eq!(acacia_audio_devices_refresh(), StatusCode::Ok);
        let refreshed = acacia_audio_devices_count();
        assert!(refreshed > 0);
        assert_eq!(acacia_audio_devices_watch(50), StatusCode::Ok);
        assert_eq!(acacia_audio_devices_is_watching(), 1);
        assert_eq!(acacia_audio_devices_count(), refreshed);
        assert_eq!(acacia_audio_devices_unwatch(), StatusCode::Ok);
        assert_eq!(acacia_audio_devices_is_watching(), 0);
    })
    .expect("no world is bound");
}

#[test]
fn unavailable_devices_report_failure_on_every_export_without_writing() {
    assert_eq!(acacia_audio_devices_count(), -1);
    assert_eq!(info(0), Err(StatusCode::InternalError));
    // SAFETY: a null buffer with capacity 0 only asks for the length.
    assert_eq!(unsafe { acacia_audio_devices_get_id(0, null_mut(), 0) }, -1);
    assert_eq!(
        // SAFETY: a null buffer with capacity 0 only asks for the length.
        unsafe { acacia_audio_devices_get_name(0, null_mut(), 0) },
        -1
    );
    let mut generation = 7u64;
    assert_eq!(
        acacia_audio_devices_get_generation(Out::from(&mut generation)),
        StatusCode::InternalError
    );
    assert_eq!(generation, 7);
    assert_eq!(acacia_audio_devices_refresh(), StatusCode::InternalError);
    assert_eq!(acacia_audio_devices_watch(100), StatusCode::InternalError);
    assert_eq!(acacia_audio_devices_unwatch(), StatusCode::InternalError);
    assert_eq!(acacia_audio_devices_is_watching(), FFI_ERROR_BOOL);
}
