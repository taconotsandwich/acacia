use super::*;
use crate::app::action_surface::ActionSurface;

fn controls_window() -> MainWindow {
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(SwPlatform { window })).unwrap();
    let ui = MainWindow::new().unwrap();
    crate::app::controls_logic::wire_controls_logic(ActionSurface::main(&ui));
    ui
}

#[test]
fn generated_field_control_rejects_a_replacement_target() {
    let ui = controls_window();
    let logic = ui.global::<crate::ControlLogic>();
    let mut context = crate::FieldEditContext {
        bound: "old".into(),
        text: "old".into(),
        target: "first".into(),
        focused: true,
        commit_on_blur: true,
        ..Default::default()
    };
    let state = logic
        .invoke_field_edit(
            Default::default(),
            crate::FieldEditEvent::Focus,
            context.clone(),
        )
        .state;
    context.text = "typed".into();
    let edit = logic.invoke_field_edit(state, crate::FieldEditEvent::Edit, context.clone());
    assert!(edit.edited);
    context.target = "second".into();
    context.bound = "new selection".into();
    let rejected = logic.invoke_field_edit(edit.state, crate::FieldEditEvent::Accept, context);
    assert!(!rejected.commit);
    assert!(rejected.replace);
    assert_eq!(rejected.text.as_str(), "new selection");
}

#[test]
fn generated_value_control_rolls_back_a_cancelled_preview() {
    let ui = controls_window();
    let logic = ui.global::<crate::ControlLogic>();
    let value_context = crate::ValueEditContext {
        value: 0.5,
        minimum: 0.0,
        maximum: 1.0,
        target: "opacity".into(),
    };
    let started = logic.invoke_value_edit(
        Default::default(),
        crate::ValueEditEvent::Begin,
        value_context.clone(),
        0.8,
        "".into(),
    );
    assert!(started.moved);
    assert_eq!(started.preview, 0.8);
    let cancelled = logic.invoke_value_edit(
        started.state,
        crate::ValueEditEvent::Cancel,
        value_context,
        0.0,
        "".into(),
    );
    assert!(cancelled.moved);
    assert_eq!(cancelled.preview, 0.5);
    assert!(!cancelled.commit);
}

#[test]
fn generated_choice_control_drops_a_stale_target() {
    let ui = controls_window();
    let logic = ui.global::<crate::ControlLogic>();
    let opened = logic.invoke_choice(
        Default::default(),
        crate::ChoiceEvent::Open,
        "first".into(),
        true,
    );
    assert!(opened.accepted);
    let stale = logic.invoke_choice(
        opened.state,
        crate::ChoiceEvent::Choose,
        "second".into(),
        true,
    );
    assert!(!stale.accepted);
    assert!(!stale.state.active);
}

#[test]
fn generated_command_policy_respects_text_focus_and_graph_clipboard() {
    let ui = controls_window();
    let bridge = ui.global::<crate::EditorBridge>();
    let mut state = crate::EditCommandState {
        can_undo: true,
        undo_name: "Move".into(),
        has_selection: true,
        text_focused: true,
        ..Default::default()
    };
    let typing = bridge.invoke_edit_commands(state.clone());
    assert!(!typing.undo && !typing.delete);
    state.text_focused = false;
    let editing = bridge.invoke_edit_commands(state.clone());
    assert!(editing.undo && editing.delete);
    assert_eq!(editing.undo_label.as_str(), "Undo Move");
    state.graph_focused = true;
    assert!(!bridge.invoke_edit_commands(state.clone()).paste);
    state.graph_clipboard = true;
    assert!(bridge.invoke_edit_commands(state).paste);
}
