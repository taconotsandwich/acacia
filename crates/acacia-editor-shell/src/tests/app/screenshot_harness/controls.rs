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
