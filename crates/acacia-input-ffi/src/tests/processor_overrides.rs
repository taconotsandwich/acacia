use super::*;
use crate::ffi_types::FfiInputProcessorOverrides;

fn overrides(scale: [f32; 2], invert: [u8; 2], deadzone: Option<f32>) -> FfiInputProcessorOverrides {
    FfiInputProcessorOverrides {
        scale_x: scale[0],
        scale_y: scale[1],
        deadzone: deadzone.unwrap_or(0.0),
        invert_x: invert[0],
        invert_y: invert[1],
        has_deadzone: u8::from(deadzone.is_some()),
    }
}

#[test]
fn processor_overrides_cross_with_flag_bytes_and_read_back() {
    let (mut world, action) = setup_world_with_typed_action("Look", "Vector2");
    enter_world(&mut world, |_| {
        let mut read = overrides([0.0, 0.0], [9, 9], Some(9.0));
        assert_eq!(
            acacia_input_processor_overrides_get(0, action, Out::from(&mut read)),
            StatusCode::Ok
        );
        assert_eq!(read, overrides([1.0, 1.0], [0, 0], None));
        let set = overrides([2.0, 0.5], [1, 0], Some(0.25));
        assert_eq!(acacia_input_processor_overrides_set(0, action, set), StatusCode::Ok);
        assert_eq!(
            acacia_input_processor_overrides_get(0, action, Out::from(&mut read)),
            StatusCode::Ok
        );
        assert_eq!(read, set);
        let cleared = overrides([2.0, 0.5], [0, 1], None);
        assert_eq!(acacia_input_processor_overrides_set(0, action, cleared), StatusCode::Ok);
        assert_eq!(
            acacia_input_processor_overrides_get(0, action, Out::from(&mut read)),
            StatusCode::Ok
        );
        assert_eq!(read, cleared);
    })
    .expect("no world is bound");
}

#[test]
fn processor_overrides_refuse_bad_flags_values_users_actions_and_outputs() {
    let (mut world, action) = setup_world_with_typed_action("Look", "Vector2");
    enter_world(&mut world, |_| {
        let valid = overrides([2.0, 0.5], [1, 0], Some(0.25));
        for bad in [
            overrides([2.0, 0.5], [2, 0], None),
            overrides([2.0, 0.5], [0, 2], None),
            FfiInputProcessorOverrides {
                has_deadzone: 2,
                ..valid
            },
            overrides([0.0, 0.5], [0, 0], None),
            overrides([1.0, 1.0], [0, 0], Some(1.0)),
        ] {
            assert_eq!(
                acacia_input_processor_overrides_set(0, action, bad),
                StatusCode::InvalidArgument,
                "{bad:?}"
            );
        }
        assert_eq!(
            acacia_input_processor_overrides_set(7, action, valid),
            StatusCode::InvalidHandle
        );
        assert_eq!(
            acacia_input_processor_overrides_set(0, action ^ 1, valid),
            StatusCode::InvalidArgument
        );
        let mut read = valid;
        assert_eq!(
            acacia_input_processor_overrides_get(7, action, Out::from(&mut read)),
            StatusCode::InvalidHandle
        );
        assert_eq!(
            acacia_input_processor_overrides_get(0, action ^ 1, Out::from(&mut read)),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_input_processor_overrides_get(0, action, Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(read, valid);
    })
    .expect("no world is bound");
}
