use slint::{ComponentHandle, SharedString};

/// Wire the `ControlLogic` Slint global to the headless widget math in
/// `acacia-ui-controls`, so the editor's native controls map pointers and format
/// values through the same implementation as the runtime UI kit.
///
/// Slint globals are per-component-instance, so this runs once for EVERY window
/// the editor creates -- the main window and each floating panel -- mirroring how
/// the asset drag-payload helpers are wired per window. A window whose
/// `ControlLogic` is left unwired would silently return `0.0` from every query,
/// so the wiring is generic over the concrete window handle and called at both
/// sites.
pub(crate) fn wire_controls_logic<'a, C>(component: &'a C)
where
    C: ComponentHandle,
    crate::ControlLogic<'a>: slint::Global<'a, C>,
{
    let logic = component.global::<crate::ControlLogic>();

    // 1:1 pass-throughs: the callback parameter order matches the function's, so
    // the function reference is the whole handler.
    logic.on_fraction(acacia_ui_controls::fraction_of_value);
    logic.on_value_at_fraction(acacia_ui_controls::value_at_fraction);
    logic.on_value_from_pointer(acacia_ui_controls::value_from_pointer);
    logic.on_linear_value(acacia_ui_controls::linear_value);

    logic.on_step_value(|value, min, max, op| {
        let op = match op {
            0 => acacia_ui_controls::StepOp::Increment,
            1 => acacia_ui_controls::StepOp::Decrement,
            2 => acacia_ui_controls::StepOp::PageIncrement,
            3 => acacia_ui_controls::StepOp::PageDecrement,
            4 => acacia_ui_controls::StepOp::Home,
            5 => acacia_ui_controls::StepOp::End,
            // An out-of-range op leaves the value untouched.
            _ => return value,
        };
        acacia_ui_controls::step_value(value, min, max, op)
    });

    logic.on_format_value(|value, precision| {
        SharedString::from(acacia_ui_controls::format_display(
            value,
            precision.max(0) as usize,
        ))
    });
}
