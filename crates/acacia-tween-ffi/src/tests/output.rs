use super::*;
use acacia_value::{Value, ValueShape};
#[test]
fn output_abi_validates_values_and_rejects_released_ids() {
    let mut lease = 0_u64;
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
        assert_eq!(lease, 0);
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
    assert_ne!(lease, 0);
    assert_eq!(
        acacia_tween::output::registry::resolve(id).unwrap().read(),
        Value::Quat(glam::Quat::IDENTITY)
    );
    assert_eq!(acacia_tween_output_release(lease), StatusCode::Ok);
    assert!(matches!(
        acacia_tween::output::registry::resolve(id),
        Err(TweenError::MissingBinding)
    ));
    assert_eq!(acacia_tween_output_release(lease), StatusCode::InvalidHandle);
    assert_eq!(acacia_tween_output_release(0), StatusCode::InvalidArgument);
    assert_eq!(
        acacia_tween_output_release(lease ^ (2 << 32)),
        StatusCode::InvalidHandle
    );
}

#[test]
fn tween_handle_tables_reject_double_destroy_and_stale_ids() {
    use crate::definition::{
        acacia_tween_definition_create, acacia_tween_definition_play, acacia_tween_definition_release,
    };
    use crate::dispatch::{acacia_tween_callback_failure, acacia_tween_callback_failures_release};
    use crate::playback::{acacia_tween_lease_control, acacia_tween_lease_release, acacia_tween_lease_snapshot};
    use crate::preview::{acacia_tween_preview_release, acacia_tween_preview_restore, acacia_tween_preview_seek};
    use crate::{TweenCallbackFailureFfi, TweenIdFfi, TweenSnapshotFfi};

    let clip = acacia_tween::TweenClip::to(
        acacia_tween::TweenTarget::<f32>::named("x").unwrap(),
        1.,
        1.,
        Default::default(),
    )
    .unwrap();
    let bytes = clip.serialize().unwrap();
    let mut def = 0_u64;
    let create_status =
        // SAFETY: `bytes` is a valid slice for `bytes.len()` bytes.
        unsafe {
            acacia_tween_definition_create(
                bytes.as_ptr(),
                bytes.len() as u32,
                acacia_scripting_core::abi::Out::from(&mut def),
            )
        };
    assert_eq!(create_status, StatusCode::Ok);
    assert_ne!(def, 0);
    assert_eq!(acacia_tween_definition_release(def), StatusCode::Ok);
    assert_eq!(acacia_tween_definition_release(def), StatusCode::InvalidHandle);
    assert_eq!(acacia_tween_definition_release(0), StatusCode::InvalidArgument);
    let mut played = TweenIdFfi::default();
    let play_status =
        // SAFETY: zero-length bindings slice is valid.
        unsafe {
            acacia_tween_definition_play(
                def,
                core::ptr::null(),
                0,
                acacia_scripting_core::abi::Out::from(&mut played),
            )
        };
    assert_eq!(play_status, StatusCode::InvalidHandle);

    let forged = 0x0001_0000_0000_0001_u64;
    let mut failure = TweenCallbackFailureFfi {
        session: 0,
        index: 0,
        generation: 0,
        message: core::ptr::null(),
        message_length: 0,
    };
    assert_eq!(
        acacia_tween_callback_failure(forged, 0, acacia_scripting_core::abi::Out::from(&mut failure)),
        StatusCode::InvalidHandle
    );
    assert_eq!(
        acacia_tween_callback_failures_release(forged),
        StatusCode::InvalidHandle
    );
    assert_eq!(acacia_tween_callback_failures_release(0), StatusCode::InvalidArgument);

    let mut snap = TweenSnapshotFfi::default();
    assert_eq!(
        acacia_tween_lease_snapshot(forged, acacia_scripting_core::abi::Out::from(&mut snap)),
        StatusCode::InvalidHandle
    );
    assert_eq!(acacia_tween_lease_control(forged, 7), StatusCode::InvalidHandle);
    assert_eq!(acacia_tween_lease_release(forged), StatusCode::InvalidHandle);
    assert_eq!(acacia_tween_lease_release(0), StatusCode::InvalidArgument);

    assert_eq!(acacia_tween_preview_seek(forged, 0.5), StatusCode::InvalidHandle);
    assert_eq!(acacia_tween_preview_restore(forged), StatusCode::InvalidHandle);
    assert_eq!(acacia_tween_preview_release(forged), StatusCode::InvalidHandle);
    assert_eq!(acacia_tween_preview_release(0), StatusCode::InvalidArgument);
}

#[test]
fn runtime_output_bindings_reject_duplicate_callback_ownership() {
    let state = OutputState::new(Value::from_f32(0.)).unwrap();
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
