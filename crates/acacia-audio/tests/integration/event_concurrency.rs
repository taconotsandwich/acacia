use super::*;
use acacia_scripting_core::FfiAudioConcurrencySettings;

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
