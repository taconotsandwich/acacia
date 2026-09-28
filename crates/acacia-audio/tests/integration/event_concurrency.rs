use super::*;
use acacia_scripting_core::{
    FfiAudioConcurrencyGroup, FfiAudioConcurrencyOptions, FfiAudioConcurrencySettings,
};

#[test]
fn voice_concurrency_ffi_shares_unicode_groups_full_width_owners_and_protection_with_events() {
    let (mut world, _receiver) = audio_world();
    let events = AudioEvents::new(&world.resource::<AudioState>(), 16, 123);
    world.insert_resource(events);
    world
        .resource_mut::<AudioState>()
        .configure_concurrency(
            "對話",
            ConcurrencySettings {
                limit_to_owner: true,
                rule: ConcurrencyRule::StopOldest,
                ..Default::default()
            },
        )
        .unwrap();
    let name = "對話".as_bytes();
    let group = FfiAudioConcurrencyGroup {
        name: name.as_ptr(),
        length: name.len() as u32,
    };
    let concurrency = FfiAudioConcurrencyOptions {
        groups: &group,
        group_count: 1,
        owner: u64::MAX,
        protect_from_stealing: 1,
    };
    enter_world(&mut world, |_| {
        let clip = make_audio_handle();
        let voice = written(|out| {
            // SAFETY: the spatializer name and the markers are null with zero
            // lengths, and the concurrency options name one group whose bytes
            // `name` holds.
            unsafe {
                acacia_audio_play(
                    clip,
                    None,
                    std::ptr::null(),
                    0,
                    None,
                    std::ptr::null(),
                    0,
                    Some(&concurrency),
                    out,
                )
            }
        })
        .unwrap();
        let asset = configured_asset(|definition| definition.concurrency = vec!["對話".into()]);
        let id = create(asset);
        assert_eq!(
            acacia_audio_event_set_concurrency_owner(id, u64::MAX),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_audio_event_start(id, 0, 1),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_event_set_concurrency_owner(id, 0),
            StatusCode::Ok
        );
        assert_eq!(acacia_audio_event_start(id, 0, 1), StatusCode::Ok);
        assert_eq!(acacia_audio_voice_stop(voice, 0, 0), StatusCode::Ok);
        release_asset_handle(asset).unwrap();
        release_asset_handle(clip).unwrap();
    })
    .expect("no world is bound");
}

#[test]
fn invalid_concurrency_arrays_fail_before_voice_admission_and_leave_outputs_unchanged() {
    let (mut world, receiver) = audio_world();
    let clip = make_audio_handle();
    let valid = FfiAudioConcurrencyGroup {
        name: b"group".as_ptr(),
        length: 5,
    };
    let mut groups = [valid, valid];
    for case in 0..7 {
        groups[0] = valid;
        let mut value = FfiAudioConcurrencyOptions {
            groups: groups.as_ptr(),
            group_count: 1,
            owner: 0,
            protect_from_stealing: 0,
        };
        match case {
            0 => value.group_count = 9,
            1 => value.groups = std::ptr::null(),
            2 => value.protect_from_stealing = 2,
            3 => groups[0].length = 257,
            4 => groups[0].name = std::ptr::null(),
            5 => {
                groups[0] = FfiAudioConcurrencyGroup {
                    name: b"\xff".as_ptr(),
                    length: 1,
                }
            }
            _ => value.group_count = 2,
        }
        let (status, voice) = enter_world(&mut world, |_| {
            kept(12345, |out| {
                // SAFETY: the spatializer name and the markers are null with
                // zero lengths. `groups` holds two groups, each naming
                // readable bytes for its length; the null pointers, the
                // count above 8 and the length above 256 are refused before
                // anything is read through them.
                unsafe {
                    acacia_audio_play(
                        clip,
                        None,
                        std::ptr::null(),
                        0,
                        None,
                        std::ptr::null(),
                        0,
                        Some(&value),
                        out,
                    )
                }
            })
        })
        .expect("no world is bound");
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(voice, 12345);
        assert!(receiver.is_empty());
        assert_eq!(world.resource::<AudioState>().voice_pool.virtual_count(), 0);
    }
    release_asset_handle(clip).unwrap();
}

#[test]
fn concurrency_configuration_requires_only_the_audio_engine_and_checks_missing_resources() {
    let (mut world, _) = audio_world();
    assert!(world.get_resource::<AudioEvents>().is_none());
    let settings = FfiAudioConcurrencySettings::from(acacia_audio::ConcurrencySettings::default());
    let mut output = settings;
    enter_world(&mut world, |_| {
        // SAFETY: `b"s"` is readable for one byte and every settings argument
        // is a live reference.
        let (configured, stored) = unsafe {
            (
                acacia_audio_configure_concurrency(b"s".as_ptr(), 1, Some(&settings)),
                acacia_audio_get_concurrency(b"s".as_ptr(), 1, Out::from(&mut output)),
            )
        };
        assert_eq!(configured, StatusCode::Ok);
        assert_eq!(stored, 1);
        assert_eq!(output, settings);
        // SAFETY: `b"s"` is readable for one byte.
        let removed = unsafe { acacia_audio_remove_concurrency(b"s".as_ptr(), 1) };
        assert_eq!(removed, StatusCode::Ok);
    })
    .expect("no world is bound");
    world.remove_resource::<AudioState>();
    enter_world(&mut world, |_| {
        // SAFETY: `b"s"` is readable for one byte and every settings argument
        // is a live reference.
        let (configured, removed, stored) = unsafe {
            (
                acacia_audio_configure_concurrency(b"s".as_ptr(), 1, Some(&settings)),
                acacia_audio_remove_concurrency(b"s".as_ptr(), 1),
                acacia_audio_get_concurrency(b"s".as_ptr(), 1, Out::from(&mut output)),
            )
        };
        assert_eq!(configured, StatusCode::InternalError);
        assert_eq!(removed, StatusCode::InternalError);
        assert_eq!(stored, -1);
        assert_eq!(output, settings);
    })
    .expect("no world is bound");
}

#[test]
fn concurrency_ffi_roundtrips_owner_and_settings_and_preserves_state_on_errors() {
    let (mut world, _) = audio_world();
    let events = AudioEvents::new(&world.resource::<AudioState>(), 512, 0x6163_6163_6961);
    world.insert_resource(events);
    let name = "對話".as_bytes();
    let len = name.len() as i32;
    let initial = FfiAudioConcurrencySettings {
        max_count: 2,
        retrigger_seconds: 0.25,
        steal_fade_seconds: 0.125,
        rule: 1,
        limit_to_owner: 1,
        steal_fade_shape: 3,
        reserved: 0,
        duck_volume_scale: 0.5,
        duck_attack_seconds: 0.02,
        duck_recovery_seconds: 0.1,
        duck_mode: 2,
        duck_can_recover: 1,
        duck_reserved: 0,
    };
    let blank = FfiAudioConcurrencySettings {
        max_count: 0,
        retrigger_seconds: 0.0,
        steal_fade_seconds: 0.0,
        rule: 0,
        limit_to_owner: 0,
        steal_fade_shape: 0,
        reserved: 0,
        duck_volume_scale: 0.0,
        duck_attack_seconds: 0.0,
        duck_recovery_seconds: 0.0,
        duck_mode: 0,
        duck_can_recover: 0,
        duck_reserved: 0,
    };
    let event = enter_world(&mut world, |_| {
        let mut output = blank;
        // SAFETY: `name` is readable for `len` bytes and every settings
        // argument is a live reference or None.
        let (absent, configured) = unsafe {
            (
                acacia_audio_get_concurrency(name.as_ptr(), len, Out::from(&mut output)),
                acacia_audio_configure_concurrency(name.as_ptr(), len, Some(&initial)),
            )
        };
        assert_eq!(absent, 0);
        assert_eq!(configured, StatusCode::Ok);
        for field in 0..13 {
            let mut input = initial;
            match field {
                0 => input.max_count = 0,
                1 => input.rule = 7,
                2 => input.limit_to_owner = 2,
                3 => input.retrigger_seconds = f32::NAN,
                4 => input.steal_fade_seconds = -1.0,
                5 => input.steal_fade_shape = 4,
                6 => input.reserved = 1,
                7 => input.duck_volume_scale = 1.1,
                8 => input.duck_attack_seconds = f32::NAN,
                9 => input.duck_recovery_seconds = -1.0,
                10 => input.duck_mode = 3,
                11 => input.duck_can_recover = 2,
                _ => input.duck_reserved = 1,
            }
            // SAFETY: `name` is readable for `len` bytes and `input` is a
            // live reference.
            let (rejected, stored) = unsafe {
                (
                    acacia_audio_configure_concurrency(name.as_ptr(), len, Some(&input)),
                    acacia_audio_get_concurrency(name.as_ptr(), len, Out::from(&mut output)),
                )
            };
            assert_eq!(rejected, StatusCode::InvalidArgument);
            assert_eq!(stored, 1);
            assert_eq!(output, initial);
        }
        // SAFETY: `name` is readable for `len` bytes, `[255]` for one byte,
        // and the null pointer comes with length 0.
        let (null_settings, bad_name, null_out, removed, gone) = unsafe {
            (
                acacia_audio_configure_concurrency(name.as_ptr(), len, None),
                acacia_audio_configure_concurrency([255].as_ptr(), 1, Some(&initial)),
                acacia_audio_get_concurrency(name.as_ptr(), len, Out::null()),
                acacia_audio_remove_concurrency(name.as_ptr(), len),
                acacia_audio_get_concurrency(name.as_ptr(), len, Out::from(&mut output)),
            )
        };
        assert_eq!(null_settings, StatusCode::InvalidArgument);
        assert_eq!(bad_name, StatusCode::InvalidArgument);
        assert_eq!(null_out, -1);
        assert_eq!(removed, StatusCode::Ok);
        assert_eq!(gone, 0);

        let asset = asset();
        let event = create(asset);
        release_asset_handle(asset).unwrap();
        assert_eq!(
            acacia_audio_event_set_concurrency_owner(event, u64::MAX),
            StatusCode::Ok
        );
        assert_eq!(
            written(|out| acacia_audio_event_get_concurrency_owner(event, out)),
            Ok(u64::MAX)
        );
        assert_eq!(
            acacia_audio_event_get_concurrency_owner(event, Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_audio_event_start(event, 0, 1), StatusCode::Ok);
        assert_eq!(
            acacia_audio_event_set_concurrency_owner(event, 0),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_audio_event_release(event), StatusCode::Ok);
        assert_eq!(
            kept(u64::MAX, |out| acacia_audio_event_get_concurrency_owner(
                event, out
            )),
            (StatusCode::InvalidArgument, u64::MAX)
        );
        event
    })
    .expect("no world is bound");

    let mut output = blank;
    // SAFETY: `name` is readable for `len` bytes and `output` is a live
    // reference.
    let unbound =
        unsafe { acacia_audio_get_concurrency(name.as_ptr(), len, Out::from(&mut output)) };
    assert_eq!(unbound, -1);
    assert_eq!(
        acacia_audio_event_set_concurrency_owner(event, 1),
        StatusCode::InternalError
    );
}
