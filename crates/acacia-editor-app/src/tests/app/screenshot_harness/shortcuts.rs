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

#[test]
fn folding_a_focused_inspector_field_keeps_window_shortcuts_available() {
    use slint::platform::PointerEventButton;
    use std::cell::Cell;

    let software = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(SwPlatform {
        window: software.clone(),
    }))
    .unwrap();
    let main = MainWindow::new().unwrap();
    let floating = crate::FloatingPanelWindow::new().unwrap();
    floating.set_panel_id("inspector".into());
    floating.set_panel_known(true);
    floating
        .window()
        .set_size(slint::LogicalSize::new(520.0, 620.0));
    crate::app::controls_logic::wire_controls_logic(ActionSurface::floating(&floating, &main));
    let bridge = floating.global::<crate::EditorBridge>();
    bridge.set_floating_menu_bar_enabled(false);
    bridge.set_can_save(true);
    bridge.set_window_focused(true);
    bridge.set_has_inspector_selection(true);
    bridge.set_inspector_target_type("node".into());
    bridge.on_claim_input({
        let weak = floating.as_weak();
        move |_| {
            weak.unwrap()
                .global::<crate::EditorBridge>()
                .set_text_input_focused(true);
            "field".into()
        }
    });
    bridge.on_release_input({
        let weak = floating.as_weak();
        move |_| {
            weak.unwrap()
                .global::<crate::EditorBridge>()
                .set_text_input_focused(false)
        }
    });
    let actions = floating.global::<crate::EditorActions>();
    actions.on_focus_window_root({
        let weak = floating.as_weak();
        move || {
            let floating = weak.unwrap();
            floating
                .global::<crate::EditorBridge>()
                .set_text_input_focused(false);
            floating.invoke_give_root_focus();
        }
    });
    let saves = Rc::new(Cell::new(0));
    actions.on_save_world({
        let saves = saves.clone();
        move || saves.set(saves.get() + 1)
    });
    let header = InspectorRow {
        group: "Transform".into(),
        editor_kind: "section-header".into(),
        field_key: "transform".into(),
        enabled: true,
        array_index: -1,
        ..Default::default()
    };
    let field = InspectorRow {
        name: "Rotation".into(),
        value: "17".into(),
        editor_kind: "text".into(),
        editable: true,
        enabled: true,
        array_index: -1,
        ..Default::default()
    };
    let panel = floating.global::<InspectorContract>();
    let folds = Rc::new(Cell::new(0));
    let commits = Rc::new(RefCell::new(Vec::new()));
    panel.on_edit_field({
        let commits = commits.clone();
        move |_, value| commits.borrow_mut().push(value.to_string())
    });
    panel.on_toggle_section_fold({
        let weak = floating.as_weak();
        let header = header.clone();
        let folds = folds.clone();
        let commits = commits.clone();
        move |_| {
            let floating = weak.unwrap();
            assert!(
                !floating
                    .global::<crate::EditorBridge>()
                    .get_text_input_focused(),
                "folding must release the field before its delegate is destroyed"
            );
            assert_eq!(commits.borrow().len(), folds.get() + 1);
            assert_eq!(commits.borrow().last().map(String::as_str), Some("23"));
            floating
                .global::<InspectorContract>()
                .set_inspector_rows(model(vec![header.clone()]));
            folds.set(folds.get() + 1);
        }
    });
    floating.show().unwrap();
    let click = |x, y| {
        let position = slint::LogicalPosition::new(x, y);
        floating
            .window()
            .dispatch_event(WindowEvent::PointerMoved { position });
        floating
            .window()
            .dispatch_event(WindowEvent::PointerPressed {
                position,
                button: PointerEventButton::Left,
            });
        floating
            .window()
            .dispatch_event(WindowEvent::PointerReleased {
                position,
                button: PointerEventButton::Left,
            });
        slint::platform::update_timers_and_animations();
    };
    for (index, header_x) in [70.0, 8.0].into_iter().enumerate() {
        panel.set_inspector_rows(model(vec![header.clone(), field.clone()]));
        let mut buffer = slint::SharedPixelBuffer::<slint::Rgb8Pixel>::new(520, 620);
        software.request_redraw();
        software.draw_if_needed(|renderer| {
            renderer.render(buffer.make_mut_slice(), 520);
        });
        click(237.0, 90.0);
        assert!(
            bridge.get_text_input_focused(),
            "numeric field must own focus"
        );
        key(floating.window(), "a".into(), true, false);
        key(floating.window(), "2".into(), false, false);
        key(floating.window(), "3".into(), false, false);
        slint::platform::update_timers_and_animations();
        click(header_x, 63.0);
        assert_eq!(folds.get(), index + 1);
        key(floating.window(), "s".into(), true, false);
        assert_eq!(saves.get(), index + 1);
    }
    floating.hide().unwrap();
}
