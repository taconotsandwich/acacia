use super::*;
pub(super) fn keyboard(
    state: &mut MountedUIInstance,
    mut stream: Option<&mut UIActionSink<'_>>,
    canvas: acacia_core::Entity,
    keyboard: &UiInputKeyStep,
) {
    let Some(node) = state
        .focused_node
        .filter(|&node| !is_within_disabled_control(state.view(), node))
    else {
        return;
    };
    match control_kind(state.view(), node) {
        Some(ControlKind::Tab) => {
            let Some(owner) = controls::panels::tabs_owner(state.view(), node) else {
                return;
            };
            let members = controls::panels::tabs(state.view(), owner)
                .into_iter()
                .filter(|&tab| focus::is_focusable(state.view(), tab))
                .collect::<Vec<_>>();
            let target = match keyboard.step.map(step_op_from_port) {
                Some(StepOp::Home) => members.first().copied(),
                Some(StepOp::End) => members.last().copied(),
                _ => None,
            };
            let Some(target) = target else {
                return;
            };
            if let Some(previous) = seat_focus(state, Some(target), UIFocusModality::Keyboard) {
                focus::flush_field_commit(
                    state,
                    stream.as_deref_mut(),
                    canvas,
                    state.target_window,
                    keyboard.modifiers,
                );
                push_focus_change(
                    state,
                    stream.as_deref_mut(),
                    canvas,
                    state.target_window,
                    keyboard.modifiers,
                    previous.map(|node| UIActionSource::new(state, node)),
                    Some(UIActionSource::new(state, target)),
                );
            }
            publish::invoke(
                state,
                stream,
                canvas,
                state.target_window,
                keyboard.modifiers,
                target,
                None,
            );
        }
        Some(ControlKind::Disclosure) => {
            let Some(owner) = controls::panels::details_owner(state.view(), node) else {
                return;
            };
            let desired = match keyboard.navigation {
                Some(acacia_ui_api::UiFocusDirection::Left) => false,
                Some(acacia_ui_api::UiFocusDirection::Right) => true,
                _ => return,
            };
            if controls::panels::expanded(state.view(), owner) != desired {
                publish::invoke(
                    state,
                    stream,
                    canvas,
                    state.target_window,
                    keyboard.modifiers,
                    node,
                    None,
                );
            }
        }
        _ => {}
    }
}
