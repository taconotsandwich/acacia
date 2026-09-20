use super::super::action_surface::ActionSurface;
use super::super::command_helpers::run_command;
use super::super::surface_sync::set_inspector_field_error_surfaces;
use super::super::ActionContext;
use crate::MainWindow;
use acacia_editor::presentation::inspector::{component_array_op_from, layer_mask_bit_set};
use acacia_editor::session::{EditorCommandResult, InspectorFieldEdit};
use slint::ComponentHandle;

fn commit(window: &MainWindow, context: &ActionContext, stamp: &str, edit: InspectorFieldEdit<'_>) {
    let result = run_command(context, window, |session| {
        session.edit_inspector_field(stamp, edit)
    });
    report_field_commit(window, context, stamp, &result);
}

fn report_field_commit(
    window: &MainWindow,
    context: &ActionContext,
    stamp: &str,
    result: &EditorCommandResult,
) {
    let mut session = context.session().borrow_mut();
    let feedback = &mut session.presentation_mut().inspector.field_feedback;
    feedback.record(stamp, result);
    set_inspector_field_error_surfaces(
        window,
        context.ui().floating_windows(),
        &feedback.stamp,
        &feedback.message,
    );
}

pub(super) fn wire_inspector_field_actions(surface: ActionSurface<'_>, context: &ActionContext) {
    let window = surface.main_window();
    let panel = surface.global::<crate::InspectorContract>();
    panel.on_rename_target({
        let context = context.clone();
        let weak = window.as_weak();
        move |stamp, value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let result = run_command(&context, &window, |session| {
                session.rename_inspector_target(stamp.as_str(), value.as_str())
            });
            report_field_commit(&window, &context, stamp.as_str(), &result);
        }
    });
    panel.on_set_asset_labels({
        let context = context.clone();
        let weak = window.as_weak();
        move |stamp, value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let result = run_command(&context, &window, |session| {
                session.set_inspector_asset_labels(stamp.as_str(), value.as_str())
            });
            report_field_commit(&window, &context, stamp.as_str(), &result);
        }
    });

    panel.on_edit_field({
        let context = context.clone();
        let weak = window.as_weak();
        move |stamp, value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            commit(
                &window,
                &context,
                stamp.as_str(),
                InspectorFieldEdit::Value(value.as_str()),
            );
        }
    });
    panel.on_edit_channel({
        let context = context.clone();
        let weak = window.as_weak();
        move |stamp, index, value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let Ok(index) = usize::try_from(index) else {
                return;
            };
            commit(
                &window,
                &context,
                stamp.as_str(),
                InspectorFieldEdit::Channel {
                    index,
                    value: value.as_str(),
                },
            );
        }
    });
    panel.on_edit_array({
        let context = context.clone();
        let weak = window.as_weak();
        move |stamp, operation, index| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let Some(operation) = component_array_op_from(operation.as_str(), index) else {
                return;
            };
            commit(
                &window,
                &context,
                stamp.as_str(),
                InspectorFieldEdit::Array(operation),
            );
        }
    });
    panel.on_edit_layer_mask_bit({
        let context = context.clone();
        let weak = window.as_weak();
        move |stamp, bit, checked| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let Ok(bit) = u8::try_from(bit) else {
                return;
            };
            commit(
                &window,
                &context,
                stamp.as_str(),
                InspectorFieldEdit::LayerBit { bit, checked },
            );
        }
    });
    panel.on_layer_mask_bit_set(|mask, bit| layer_mask_bit_set(mask.as_str(), bit));
}
