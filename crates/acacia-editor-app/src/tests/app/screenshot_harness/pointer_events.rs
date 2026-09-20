use super::*;
use crate::app::action_surface::ActionSurface;
use slint::platform::{PointerEventButton, WindowEvent};
use slint::{ComponentHandle, Model};
use std::cell::RefCell;

#[test]
fn dock_tabs_deliver_captured_pointer_gestures() {
    let software = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(SwPlatform {
        window: software.clone(),
    }))
    .unwrap();
    let ui = MainWindow::new().unwrap();
    software.set_size(slint::PhysicalSize::new(1100, 720));
    crate::app::controls_logic::wire_controls_logic(ActionSurface::main(&ui));
    let mut dock = acacia_editor::dock::controller::DockState::new();
    dock.set_area(1100.0, 660.0);
    crate::dock::bind::push_models(&mut dock, &ui);
    let events = Rc::new(RefCell::new(Vec::new()));
    ui.global::<crate::EditorActions>().on_panel_drag_started({
        let events = events.clone();
        move |id| events.borrow_mut().push(format!("start:{id}"))
    });
    ui.global::<crate::EditorActions>().on_panel_drag_dropped({
        let events = events.clone();
        move |_, _| events.borrow_mut().push("drop".into())
    });
    ui.show().unwrap();
    let mut buffer = slint::SharedPixelBuffer::<slint::Rgb8Pixel>::new(1100, 720);
    software.draw_if_needed(|renderer| {
        renderer.render(buffer.make_mut_slice(), 1100);
    });
    let bridge = ui.global::<crate::EditorBridge>();
    let leaf = bridge
        .get_dock_leaves()
        .iter()
        .find(|leaf| leaf.tabs.iter().any(|tab| tab.panel_id == "profiler"))
        .unwrap();
    let tab = leaf
        .tabs
        .iter()
        .position(|tab| tab.panel_id == "profiler")
        .unwrap();
    let tab_width = (leaf.w / leaf.tabs.row_count() as f32).clamp(56.0, 120.0);
    let start = slint::LogicalPosition::new(leaf.x + (tab as f32 + 0.5) * tab_width, leaf.y + 53.0);
    ui.window()
        .dispatch_event(WindowEvent::PointerMoved { position: start });
    ui.window().dispatch_event(WindowEvent::PointerPressed {
        position: start,
        button: PointerEventButton::Left,
    });
    assert_eq!(
        bridge.get_panel_pointer_state().phase,
        1,
        "tab press must reach the shared gesture controller at {start:?}"
    );
    crate::dock::bind::push_models(&mut dock, &ui);
    slint::platform::update_timers_and_animations();
    software.draw_if_needed(|renderer| {
        renderer.render(buffer.make_mut_slice(), 1100);
    });
    let end = slint::LogicalPosition::new(start.x + 20.0, start.y - 40.0);
    ui.window()
        .dispatch_event(WindowEvent::PointerMoved { position: end });
    assert_eq!(
        bridge.get_panel_pointer_state().phase,
        2,
        "pointer capture must survive leaving the tab"
    );
    ui.window().dispatch_event(WindowEvent::PointerReleased {
        position: end,
        button: PointerEventButton::Left,
    });
    assert_eq!(&*events.borrow(), &["start:profiler", "drop"]);
    assert_eq!(bridge.get_panel_pointer_state().phase, 0);
}
