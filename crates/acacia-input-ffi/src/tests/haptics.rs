use super::*;
use crate::ffi_types::FfiInputTriggerEffect;
use acacia_scripting_ffi::ffi::curve::{FfiCurveKey, FfiCurveValue};

/// A world whose primary user holds test pad 5, its haptics logged.
fn world_with_a_paired_pad() -> World {
    let mut world = setup_world_with_input();
    world.insert_resource(crate::test_haptics::HapticLog::default());
    let frame = br#"{"devices":[{"id":5,"layout":"TestPad","name":"Pad"}]}"#;
    enter_world(&mut world, |_| {
        // SAFETY: `frame` borrows static JSON bytes of exact length `frame.len()`.
        let status = unsafe { acacia_input_test_world_device_frame(frame.as_ptr(), frame.len() as i32) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(acacia_input_pair_device(0, 5), StatusCode::Ok);
    })
    .expect("no world is bound");
    world
}

fn haptics_log() -> serde_json::Value {
    let mut log = [0u8; 2048];
    // SAFETY: `log` holds 2048 writable bytes matching capacity 2048.
    let len = unsafe { acacia_input_test_world_haptics(log.as_mut_ptr(), 2048) };
    serde_json::from_slice(&log[..len as usize]).expect("haptics log is JSON")
}

fn step_key(time: f32, value: f32) -> FfiCurveKey {
    FfiCurveKey {
        time,
        value: FfiCurveValue {
            x: value,
            ..FfiCurveValue::default()
        },
        ..FfiCurveKey::default()
    }
}

fn effect(kind: u8, start: f32, end: f32, strength: f32, amplitude: f32, frequency: f32) -> FfiInputTriggerEffect {
    FfiInputTriggerEffect {
        kind,
        start,
        end,
        strength,
        amplitude,
        frequency,
    }
}

#[test]
fn trigger_motors_effects_and_light_bar_reach_the_paired_pad() {
    let mut world = world_with_a_paired_pad();
    enter_world(&mut world, |_| {
        assert_eq!(acacia_input_user_rumble_triggers(0, 0.5, 1.0, 0.25), StatusCode::Ok);
        let effects = [
            (0, effect(0, 0.0, 0.0, 0.0, 0.0, 0.0)),
            (1, effect(1, 0.25, 0.0, 0.5, 0.0, 0.0)),
            (0, effect(2, 0.25, 0.75, 1.0, 0.0, 0.0)),
            (1, effect(3, 0.5, 0.0, 0.0, 0.75, 40.0)),
        ];
        for (trigger, effect) in effects {
            assert_eq!(acacia_input_user_set_trigger_effect(0, trigger, effect), StatusCode::Ok);
        }
        assert_eq!(acacia_input_user_set_light_bar_color(0, 0.0, 0.5, 1.0), StatusCode::Ok);
        let log = haptics_log();
        let calls = log.as_array().expect("a list of calls");
        let outputs = calls
            .iter()
            .map(|call| call["Output"].as_str().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(
            outputs,
            [
                "Triggers",
                "TriggerEffect",
                "TriggerEffect",
                "TriggerEffect",
                "TriggerEffect",
                "LightBar"
            ]
        );
        assert_eq!(
            (calls[0]["Low"].as_f64(), calls[0]["High"].as_f64()),
            (Some(0.5), Some(1.0))
        );
        assert_eq!(calls[0]["Duration"].as_f64(), Some(0.25));
        let triggers = calls[1..5]
            .iter()
            .map(|call| call["Trigger"].as_str().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(triggers, ["Left", "Right", "Left", "Right"]);
        assert_eq!(calls[1]["Effect"], serde_json::json!("Off"));
        assert_eq!(
            calls[2]["Effect"],
            serde_json::json!({"Resistance": {"start": 0.25, "strength": 0.5}})
        );
        assert_eq!(
            calls[3]["Effect"],
            serde_json::json!({"Weapon": {"start": 0.25, "end": 0.75, "strength": 1.0}})
        );
        assert_eq!(
            calls[4]["Effect"],
            serde_json::json!({"Vibration": {"start": 0.5, "amplitude": 0.75, "frequency": 40.0}})
        );
        assert_eq!(calls[5]["Color"], serde_json::json!([0.0, 0.5, 1.0]));
    })
    .expect("no world is bound");
}

#[test]
fn haptics_refuse_bad_values_unknown_kinds_and_missing_users() {
    let mut world = world_with_a_paired_pad();
    enter_world(&mut world, |_| {
        assert_eq!(
            acacia_input_user_rumble_triggers(0, 1.5, 0.0, 0.25),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_input_user_rumble_triggers(0, 0.5, 0.5, -1.0),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_input_user_rumble_triggers(7, 0.5, 0.5, 0.25),
            StatusCode::InvalidHandle
        );
        let resistance = effect(1, 0.25, 0.0, 0.5, 0.0, 0.0);
        assert_eq!(
            acacia_input_user_set_trigger_effect(0, 2, resistance),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_input_user_set_trigger_effect(0, 0, effect(4, 0.0, 0.0, 0.0, 0.0, 0.0)),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_input_user_set_trigger_effect(0, 0, effect(2, 0.75, 0.25, 0.5, 0.0, 0.0)),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_input_user_set_trigger_effect(7, 0, resistance),
            StatusCode::InvalidHandle
        );
        assert_eq!(
            acacia_input_user_set_light_bar_color(0, 1.5, 0.0, 0.0),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_input_user_set_light_bar_color(7, 1.0, 0.0, 0.0),
            StatusCode::InvalidHandle
        );
        assert_eq!(haptics_log(), serde_json::json!([]));
    })
    .expect("no world is bound");
}

#[test]
fn rumble_curves_cross_as_keys_and_play_at_each_poll() {
    let mut world = world_with_a_paired_pad();
    let low = [step_key(0.0, 1.0), step_key(0.025, 0.5), step_key(0.04, 0.25)];
    let high = [step_key(0.0, 0.25)];
    let step = 0;
    let clamp = 0;
    enter_world(&mut world, |_| {
        // SAFETY: each key pointer borrows its array with its exact length.
        let status = unsafe {
            acacia_input_user_rumble_curves(
                0,
                low.as_ptr(),
                low.len() as u32,
                step,
                clamp,
                clamp,
                high.as_ptr(),
                high.len() as u32,
                step,
                clamp,
                clamp,
            )
        };
        assert_eq!(status, StatusCode::Ok);
        for _ in 0..3 {
            assert_eq!(acacia_input_test_world_poll_providers(), StatusCode::Ok);
        }
        let log = haptics_log();
        let calls = log.as_array().expect("a list of calls");
        let lows = calls
            .iter()
            .map(|call| call["Low"].as_f64().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(lows, [1.0, 1.0, 0.5, 0.0]);
        assert!(calls[..3].iter().all(|call| call["High"].as_f64() == Some(0.25)));
        assert_eq!(calls[3]["Stopped"], serde_json::json!(true));

        // SAFETY: a null key pointer with a count above zero is refused before it is read.
        let missing = unsafe {
            acacia_input_user_rumble_curves(0, std::ptr::null(), 1, step, clamp, clamp, high.as_ptr(), 1, 0, 0, 0)
        };
        assert_eq!(missing, StatusCode::InvalidArgument);
        // SAFETY: each key pointer borrows its array with its exact length.
        let bad_mode = unsafe {
            acacia_input_user_rumble_curves(0, low.as_ptr(), 3, step, clamp, clamp, high.as_ptr(), 1, 0, 0, 9)
        };
        assert_eq!(bad_mode, StatusCode::InvalidArgument);
        let above = [step_key(0.0, 1.5)];
        // SAFETY: each key pointer borrows its array with its exact length.
        let loud = unsafe {
            acacia_input_user_rumble_curves(0, above.as_ptr(), 1, step, clamp, clamp, high.as_ptr(), 1, 0, 0, 0)
        };
        assert_eq!(loud, StatusCode::InvalidArgument);
        // SAFETY: each key pointer borrows its array with its exact length.
        let nobody = unsafe {
            acacia_input_user_rumble_curves(7, low.as_ptr(), 3, step, clamp, clamp, high.as_ptr(), 1, 0, 0, 0)
        };
        assert_eq!(nobody, StatusCode::InvalidHandle);
        assert_eq!(haptics_log().as_array().map(Vec::len), Some(4));
    })
    .expect("no world is bound");
}

#[test]
fn the_rumble_setting_crosses_as_a_flag_byte_and_a_strength() {
    let mut world = world_with_a_paired_pad();
    enter_world(&mut world, |_| {
        let mut enabled = 9u8;
        let mut strength = -1.0f32;
        assert_eq!(acacia_input_rumble_get_enabled(Out::from(&mut enabled)), StatusCode::Ok);
        assert_eq!(
            acacia_input_rumble_get_strength(Out::from(&mut strength)),
            StatusCode::Ok
        );
        assert_eq!((enabled, strength), (1, 1.0));
        assert_eq!(
            acacia_input_rumble_get_enabled(Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_input_rumble_get_strength(Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_input_rumble_set_strength(1.5), StatusCode::InvalidArgument);
        assert_eq!(acacia_input_rumble_set_strength(f32::NAN), StatusCode::InvalidArgument);
        assert_eq!(acacia_input_rumble_set_enabled(2), StatusCode::InvalidArgument);

        assert_eq!(acacia_input_rumble_set_strength(0.5), StatusCode::Ok);
        assert_eq!(acacia_input_user_rumble_triggers(0, 0.5, 1.0, 0.25), StatusCode::Ok);
        assert_eq!(acacia_input_rumble_set_enabled(0), StatusCode::Ok);
        assert_eq!(acacia_input_user_rumble_triggers(0, 0.5, 1.0, 0.25), StatusCode::Ok);
        assert_eq!(acacia_input_rumble_get_enabled(Out::from(&mut enabled)), StatusCode::Ok);
        assert_eq!(
            acacia_input_rumble_get_strength(Out::from(&mut strength)),
            StatusCode::Ok
        );
        assert_eq!((enabled, strength), (0, 0.5));
        let log = haptics_log();
        let calls = log.as_array().expect("a list of calls");
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0]["Output"], serde_json::json!("Triggers"));
        assert_eq!(
            (calls[0]["Low"].as_f64(), calls[0]["High"].as_f64()),
            (Some(0.25), Some(0.5))
        );
        assert_eq!(calls[1]["Stopped"], serde_json::json!(true));
        assert_eq!(acacia_input_rumble_set_enabled(1), StatusCode::Ok);
        assert_eq!(acacia_input_rumble_get_enabled(Out::from(&mut enabled)), StatusCode::Ok);
        assert_eq!(enabled, 1);
    })
    .expect("no world is bound");
}
