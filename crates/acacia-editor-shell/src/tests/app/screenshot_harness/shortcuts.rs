use super::*;
use crate::app::action_surface::ActionSurface;
use slint::platform::{Key, WindowEvent};
use std::cell::RefCell;

struct ShortcutPlatform;

impl Platform for ShortcutPlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer))
    }
}

fn key(window: &slint::Window, text: slint::SharedString, control: bool, shift: bool) {
    for (enabled, modifier) in [(control, Key::Control), (shift, Key::Shift)] {
        if enabled {
            window.dispatch_event(WindowEvent::KeyPressed {
                text: modifier.into(),
            });
        }
    }
    window.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
    window.dispatch_event(WindowEvent::KeyReleased { text });
    for (enabled, modifier) in [(shift, Key::Shift), (control, Key::Control)] {
        if enabled {
            window.dispatch_event(WindowEvent::KeyReleased {
                text: modifier.into(),
            });
        }
    }
}

#[test]
fn floating_window_shortcuts_dispatch_once_and_respect_editing_gates() {
    slint::platform::set_platform(Box::new(ShortcutPlatform)).unwrap();
    let main = MainWindow::new().unwrap();
    let floating = crate::FloatingPanelWindow::new().unwrap();
    crate::app::controls_logic::wire_controls_logic(ActionSurface::floating(&floating, &main));
    let bridge = floating.global::<crate::EditorBridge>();
    bridge.set_floating_menu_bar_enabled(false);
    bridge.set_can_save(true);
    bridge.set_can_undo(true);
    bridge.set_can_redo(true);
    bridge.set_has_selection(true);
    let events = Rc::new(RefCell::new(Vec::new()));
    let actions = floating.global::<crate::EditorActions>();
    actions.on_save_world({
        let events = events.clone();
        move || events.borrow_mut().push("save")
    });
    actions.on_undo({
        let events = events.clone();
        move || events.borrow_mut().push("undo")
    });
    actions.on_redo({
        let events = events.clone();
        move || events.borrow_mut().push("redo")
    });
    actions.on_delete_node({
        let events = events.clone();
        move || events.borrow_mut().push("delete")
    });
    actions.on_clear_selection({
        let events = events.clone();
        move || events.borrow_mut().push("clear")
    });
    floating.show().unwrap();
    floating.invoke_give_root_focus();

    key(floating.window(), "s".into(), true, false);
    key(floating.window(), "z".into(), true, false);
    key(floating.window(), "Z".into(), true, true);
    key(floating.window(), Key::Delete.into(), false, false);
    key(floating.window(), Key::Escape.into(), false, false);
    assert_eq!(
        &*events.borrow(),
        &["save", "undo", "redo", "delete", "clear"]
    );

    events.borrow_mut().clear();
    bridge.set_text_input_focused(true);
    key(floating.window(), "z".into(), true, false);
    key(floating.window(), "Z".into(), true, true);
    key(floating.window(), Key::Backspace.into(), false, false);
    key(floating.window(), Key::Escape.into(), false, false);
    assert!(
        events.borrow().is_empty(),
        "text editing must retain its keys"
    );

    bridge.set_text_input_focused(false);
    bridge.set_is_playing(true);
    key(floating.window(), "s".into(), true, false);
    key(floating.window(), "z".into(), true, false);
    key(floating.window(), Key::Delete.into(), false, false);
    assert!(
        events.borrow().is_empty(),
        "Play must retain the existing command gates"
    );
    floating.hide().unwrap();
}
