use super::*;
use PipelineConstantType::{Bool, F16, F32, I32, U32};
use PipelineConstantValue as Value;

fn value(ty: PipelineConstantType, number: f64) -> Option<PipelineConstantValue> {
    constant_value(ty, number).ok()
}

#[test]
fn a_constant_takes_its_override_type_only_when_the_value_fits_it() {
    assert_eq!(value(Bool, 0.0), Some(Value::Bool(false)));
    assert_eq!(value(Bool, 1.0), Some(Value::Bool(true)));
    assert_eq!(value(Bool, 0.5), None);

    assert_eq!(value(I32, -7.0), Some(Value::I32(-7)));
    assert_eq!(value(I32, f64::from(i32::MIN)), Some(Value::I32(i32::MIN)));
    assert_eq!(value(I32, f64::from(i32::MAX)), Some(Value::I32(i32::MAX)));
    assert_eq!(value(I32, f64::from(i32::MIN) - 1.0), None);
    assert_eq!(value(I32, f64::from(i32::MAX) + 1.0), None);
    assert_eq!(value(I32, 1.5), None);

    assert_eq!(value(U32, 0.0), Some(Value::U32(0)));
    assert_eq!(value(U32, 7.0), Some(Value::U32(7)));
    assert_eq!(value(U32, f64::from(u32::MAX)), Some(Value::U32(u32::MAX)));
    assert_eq!(value(U32, -1.0), None);
    assert_eq!(value(U32, f64::from(u32::MAX) + 1.0), None);
    assert_eq!(value(U32, 2.5), None);

    assert_eq!(value(F32, 0.25), Some(Value::F32(0.25)));
    assert_eq!(value(F32, f64::from(f32::MIN)), Some(Value::F32(f32::MIN)));
    assert_eq!(value(F32, f64::from(f32::MAX)), Some(Value::F32(f32::MAX)));
    assert_eq!(value(F32, f64::from(f32::MIN) * 2.0), None);
    assert_eq!(value(F32, f64::from(f32::MAX) * 2.0), None);

    assert_eq!(value(F16, 1.0), None, "f16 constants are baked at build time");
}

#[test]
fn a_constant_that_is_not_finite_is_refused() {
    for ty in [Bool, I32, U32, F16, F32] {
        for not_finite in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(value(ty, not_finite), None, "{ty:?} {not_finite}");
        }
    }
}
