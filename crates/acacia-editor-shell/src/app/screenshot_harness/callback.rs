use super::*;
use std::cell::Cell;

#[test]
fn headless_slint_callback_drives_exact_control_state_transition() {
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(SwPlatform { window }))
        .expect("install the headless Slint software platform");
    let ui = MainWindow::new().expect("construct MainWindow on the headless platform");
    crate::app::controls_logic::wire_controls_logic(&ui);
    let logic = ui.global::<crate::ControlLogic>();
    let value = Cell::new(40.0_f32);

    value.set(logic.invoke_step_value(value.get(), 0.0, 100.0, 2));
    assert_eq!(
        value.get(),
        50.0,
        "page-increment must move the exact control value across the generated Slint callback"
    );

    value.set(logic.invoke_step_value(value.get(), 0.0, 100.0, 99));
    assert_eq!(
        value.get(),
        50.0,
        "an unknown operation must cross the same callback and leave product state unchanged"
    );
}
