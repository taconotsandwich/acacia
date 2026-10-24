#[test]
fn finger_radius_is_bindable() {
    let mut raw = crate::raw::RawDeviceState::new();
    let interner = crate::control_path::ControlPathInterner::new();
    raw.touch.fingers[2].radius = 6.5;
    assert_eq!(
        crate::raw_control::resolve_control_value("TouchScreen/Finger2/Radius", &raw, &interner),
        crate::types::ActionValue::Axis(6.5)
    );
}
