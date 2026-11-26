use acacia_scripting_core::abi::Out;
use acacia_tween::TweenCurveKey as Key;

fn key(time: f32, value: f32, tangent: f32) -> Key {
    Key {
        time,
        value,
        in_tangent: tangent,
        out_tangent: tangent,
    }
}

#[test]
fn raw_curve_ownership_and_boundary_validation_do_not_require_a_world() {
    use acacia_scripting_core::StatusCode;
    use acacia_tween_ffi::{
        acacia_tween_curve_create, acacia_tween_curve_evaluate, acacia_tween_curve_release,
    };
    let keys = [key(0.0, 0.0, 0.0), key(1.0, 1.0, 2.0)];
    let mut pointer = std::ptr::null_mut();
    let mut value = 0.0;
    // SAFETY: input/output storage is valid and aligned; the returned ownership is
    // used only before being released, exactly once, at the end of this scope.
    unsafe {
        assert_eq!(
            acacia_tween_curve_create(keys.as_ptr(), 2, 1, Out::from(&mut pointer)),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_tween_curve_evaluate(pointer, 0.5, Out::from(&mut value)),
            StatusCode::Ok
        );
        assert_eq!(value, 0.25);
        assert_eq!(
            acacia_tween_curve_evaluate(pointer, f32::NAN, Out::from(&mut value)),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_tween_curve_release(pointer), StatusCode::Ok);
        assert_eq!(
            acacia_tween_curve_create(keys.as_ptr(), 2, 99, Out::from(&mut pointer)),
            StatusCode::InvalidArgument
        );
        assert!(pointer.is_null());
        assert_eq!(acacia_tween_curve_release(pointer), StatusCode::Ok);
    }
}
