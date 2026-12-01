use super::*;
use acacia_value::{Value, ValueShape};
#[test]
fn output_abi_validates_values_and_rejects_released_ids() {
    let mut lease = core::ptr::null_mut();
    let mut id = 0;
    {
        assert_eq!(
            acacia_tween_output_create(
                ValueShape::Color as u8,
                2.,
                0.,
                0.,
                1.,
                acacia_scripting_core::abi::Out::from(&mut lease),
                acacia_scripting_core::abi::Out::from(&mut id)
            ),
            StatusCode::InvalidArgument
        );
        assert!(lease.is_null());
        assert_eq!(
            acacia_tween_output_create(
                ValueShape::Float as u8,
                f32::NAN,
                0.,
                0.,
                0.,
                acacia_scripting_core::abi::Out::from(&mut lease),
                acacia_scripting_core::abi::Out::from(&mut id)
            ),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_tween_output_create(
                ValueShape::Quat as u8,
                0.,
                0.,
                0.,
                0.,
                acacia_scripting_core::abi::Out::from(&mut lease),
                acacia_scripting_core::abi::Out::from(&mut id)
            ),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_tween_output_create(
                9,
                0.,
                0.,
                0.,
                1.,
                acacia_scripting_core::abi::Out::from(&mut lease),
                acacia_scripting_core::abi::Out::from(&mut id)
            ),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_tween_output_create(
                ValueShape::Quat as u8,
                0.,
                0.,
                0.,
                2.,
                acacia_scripting_core::abi::Out::from(&mut lease),
                acacia_scripting_core::abi::Out::from(&mut id)
            ),
            StatusCode::Ok
        );
    }
    assert_eq!(registry::resolve(id).unwrap().read(), Value::Quat(glam::Quat::IDENTITY));
    // SAFETY: consumes the ownership just returned, with no concurrent users.
    unsafe {
        assert_eq!(acacia_tween_output_release(lease), StatusCode::Ok);
    }
    assert!(matches!(registry::resolve(id), Err(TweenError::MissingBinding)));
}

#[test]
fn runtime_output_bindings_reject_duplicate_callback_ownership() {
    let state = OutputState::new(Value::from_f32(0.)).unwrap();
    registry::register(&state);
    let clip = acacia_tween::TweenClip::to(
        acacia_tween::TweenTarget::<f32>::named("x").unwrap(),
        1.,
        1.,
        Default::default(),
    )
    .unwrap();
    let mut wire: serde_json::Value = serde_json::from_slice(&clip.serialize().unwrap()).unwrap();
    wire["nodes"][0]["target"] = serde_json::json!({"output":state.id,"output_callback":42});
    let bytes = serde_json::to_vec(&wire).unwrap();
    assert!(acacia_tween::wire::decode(&bytes).is_ok());
    assert_eq!(
        acacia_tween::TweenClip::deserialize(&bytes).unwrap_err(),
        TweenError::InvalidComposition
    );
    drop(state);
    assert_eq!(
        acacia_tween::wire::decode(&bytes).unwrap_err(),
        TweenError::MissingBinding
    );
}
