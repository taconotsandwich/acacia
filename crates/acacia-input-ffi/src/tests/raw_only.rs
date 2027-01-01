use crate::ffi_types::FfiTextInputPurpose;
use crate::{
    acacia_input_get_frame_number, acacia_input_keyboard_is_held, acacia_input_keyboard_text,
    acacia_input_motion_sensor_permission, acacia_input_motion_sensors_get_enabled,
    acacia_input_motion_sensors_set_enabled, acacia_input_pop_context, acacia_input_push_context,
    acacia_input_test_world_hold_keys, acacia_input_test_world_text, acacia_input_text_session_begin,
    acacia_input_text_session_end,
};
use acacia_ecs::World;
use acacia_ffi_abi::Out;
use acacia_input::MotionSensorPermission;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::{FfiBool, StatusCode};

#[test]
fn contexts_report_the_disabled_switch_and_raw_input_still_works() {
    let mut world = World::new();
    world.insert_resource(acacia_input::engine::input_new());
    enter_world(&mut world, |_| {
        let map = b"Gameplay";
        // SAFETY: both string arguments cover the same readable byte slice.
        let context = unsafe { acacia_input_push_context(0, map.as_ptr(), 8, 0, map.as_ptr(), 8, 0, 1) };
        assert_eq!(context, u32::MAX);
        assert_eq!(
            peek_last_error(),
            "input action maps require [build.features] input_maps"
        );
        assert_eq!(acacia_input_pop_context(0, 1), StatusCode::Unsupported);

        let text_session = acacia_input_text_session_begin(1, 0.0, 0.0, 0.0, 0.0, 0, 1, FfiTextInputPurpose::TEXT);
        assert_ne!(text_session, 0);
        let key = b"Space";
        let text = b"abc";
        let mut output = [0; 8];
        // SAFETY: each buffer is valid for the byte count supplied.
        unsafe {
            assert_eq!(acacia_input_test_world_hold_keys(key.as_ptr(), 5), StatusCode::Ok);
            assert_eq!(acacia_input_keyboard_is_held(key.as_ptr(), 5), FfiBool::TRUE);
            assert_eq!(
                acacia_input_test_world_text(2, text.as_ptr(), 3, -1, -1),
                StatusCode::Ok
            );
            assert_eq!(acacia_input_keyboard_text(output.as_mut_ptr(), 8), 3);
        }
        assert_eq!(acacia_input_get_frame_number(), 1);
        assert_eq!(&output[..3], text);
        assert_eq!(acacia_input_text_session_end(text_session), StatusCode::Ok);

        let mut enabled = 99u8;
        assert_eq!(
            acacia_input_motion_sensors_get_enabled(Out::from(&mut enabled)),
            StatusCode::Ok
        );
        assert_eq!(enabled, 0);
        assert_eq!(acacia_input_motion_sensors_set_enabled(2), StatusCode::InvalidArgument);
        assert_eq!(acacia_input_motion_sensors_set_enabled(1), StatusCode::Ok);
        assert_eq!(
            acacia_input_motion_sensors_get_enabled(Out::from(&mut enabled)),
            StatusCode::Ok
        );
        assert_eq!(enabled, 1);
        let mut permission = 99u8;
        assert_eq!(
            acacia_input_motion_sensor_permission(Out::from(&mut permission)),
            StatusCode::Ok
        );
        assert_eq!(permission, MotionSensorPermission::Denied as u8);
        assert_eq!(acacia_input_motion_sensors_set_enabled(0), StatusCode::Ok);
        assert_eq!(
            acacia_input_motion_sensors_get_enabled(Out::from(&mut enabled)),
            StatusCode::Ok
        );
        assert_eq!(enabled, 0);
        assert_eq!(
            acacia_input_motion_sensors_get_enabled(Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_input_motion_sensor_permission(Out::null()),
            StatusCode::InvalidArgument
        );
    })
    .unwrap();
}
