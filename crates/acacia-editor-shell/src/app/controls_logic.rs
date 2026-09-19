use slint::SharedString;

use super::action_surface::ActionSurface;

mod choice;
mod commands;
mod field;
mod follow_scroll;
mod pointer;
mod preview;
mod value;

/// Wire the `ControlLogic` Slint global to the headless widget math in
/// `acacia-ui-controls`, so the editor's native controls map pointers and format
/// values through the same implementation as the runtime UI kit.
///
/// Slint globals are per-component-instance, so this runs once for EVERY window
/// the editor creates -- the main window and each floating panel -- like every
/// other installer in the action registry. A window whose `ControlLogic` is left
/// unwired would silently return `0.0` from every query.
pub(crate) fn wire_controls_logic(surface: ActionSurface<'_>) {
    commands::wire_commands(surface);
    let logic = surface.global::<crate::ControlLogic>();
    logic.on_build_actions(|targets, run, building, playing| {
        let actions =
            acacia_editor::presentation::build::BuildActions::new(targets, run, building, playing);
        crate::BuildActions {
            configure: actions.configure,
            build: actions.build,
            run: actions.run,
        }
    });
    logic.on_array_actions(|index, fixed, editable, value| {
        let actions = acacia_editor::presentation::inspector::ArrayActions::new(
            index, fixed, editable, &value,
        );
        crate::ArrayActions {
            structure: actions.structure,
            move_up: actions.move_up,
            count_label: actions.count_label.into(),
        }
    });
    logic.on_field_edit(field::transition);
    logic.on_follow_scroll(follow_scroll::transition);
    logic.on_pointer_gesture(pointer::transition);
    logic.on_preview_interaction(preview::transition);
    logic.on_value_edit(value::transition);
    logic.on_choice(choice::transition);

    // 1:1 pass-throughs: the callback parameter order matches the function's, so
    // the function reference is the whole handler.
    logic.on_fraction(acacia_ui_controls::fraction_of_value);
    logic.on_value_at_fraction(acacia_ui_controls::value_at_fraction);
    logic.on_value_from_pointer(acacia_ui_controls::value_from_pointer);
    logic.on_linear_value(acacia_ui_controls::linear_value);
    logic.on_tree_drop_target(|source, y, height, count| {
        use acacia_ui_controls::TreeDropZone;
        match acacia_ui_controls::tree_drop_target(source, y, height, count.max(0) as usize) {
            Some(target) => crate::TreeDropTarget {
                index: target.index as i32,
                zone: match target.zone {
                    TreeDropZone::Before => 0,
                    TreeDropZone::Inside => 1,
                    TreeDropZone::After => 2,
                },
            },
            None => crate::TreeDropTarget { index: -1, zone: 1 },
        }
    });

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
