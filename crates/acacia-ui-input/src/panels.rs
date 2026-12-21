use super::*;

pub(super) fn keyboard(
    world: &mut World,
    state: &mut MountedUIInstance,
    mut stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    keyboard: &UIInputKeyStep,
) {
    let (node, kind) = {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        let Some(node) = state
            .focused_node
            .filter(|&node| !is_within_disabled_control(view, node))
        else {
            return;
        };
        (node, control_kind(view, node))
    };
    match kind {
        Some(ControlKind::Tab) => {
            let target = {
                let views = UIWorldViews::new(world);
                let view = views.tree(state);
                let Some(owner) = controls::panels::tabs_owner(view, node) else {
                    return;
                };
                let members = controls::panels::tabs(view, owner)
                    .into_iter()
                    .filter(|&tab| focus::is_focusable(view, tab))
                    .collect::<Vec<_>>();
                match keyboard.step.map(step_op_from_port) {
                    Some(StepOp::Home) => members.first().copied(),
                    Some(StepOp::End) => members.last().copied(),
                    _ => None,
                }
            };
            let Some(target) = target else {
                return;
            };
            if let Some(previous) = seat_focus(world, state, Some(target), UIFocusModality::Keyboard) {
                focus::flush_field_commit(
                    world,
                    state,
                    stream.as_deref_mut(),
                    canvas,
                    state.target_window,
                    keyboard.modifiers,
                );
                push_focus_change(
                    world,
                    state,
                    stream.as_deref_mut(),
                    canvas,
                    state.target_window,
                    keyboard.modifiers,
                    previous.map(|node| UIActionSource::new(world, state, node)),
                    Some(UIActionSource::new(world, state, target)),
                );
            }
            publish::invoke(
                world,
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
            let desired = match keyboard.navigation {
                Some(UIFocusDirection::Left) => false,
                Some(UIFocusDirection::Right) => true,
                _ => return,
            };
            let should_invoke = {
                let views = UIWorldViews::new(world);
                let view = views.tree(state);
                let Some(owner) = controls::panels::details_owner(view, node) else {
                    return;
                };
                controls::panels::expanded(view, owner) != desired
            };
            if should_invoke {
                publish::invoke(
                    world,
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
