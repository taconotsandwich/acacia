use super::*;
use crate::panels::{ASSETS, INSPECTOR};

fn dock() -> DockState {
    let mut dock = DockState::new();
    dock.set_area(1200.0, 800.0);
    dock.resolve();
    dock
}

#[test]
fn only_the_source_window_can_change_or_complete_its_drag() {
    let mut dock = dock();
    let other = DockWindow::Floating(ASSETS.into());
    assert!(dock.begin_panel_drag(DockWindow::Main, INSPECTOR));
    assert!(!dock.begin_panel_drag(other.clone(), ASSETS));
    dock.move_panel_drag(&other, [-100.0, -100.0]);
    assert_eq!(dock.panel_drag().unwrap().position, [0.0; 2]);
    assert!(!dock.cancel_panel_drag(&other));
    assert_eq!(
        dock.finish_panel_drag(&other, [-100.0, -100.0]),
        PanelDrop::None
    );
    assert!(dock.cancel_panel_drag(&DockWindow::Main));
    assert_eq!(
        dock.finish_panel_drag(&DockWindow::Main, [-100.0, -100.0]),
        PanelDrop::None
    );
    assert!(!dock.is_floating(INSPECTOR));
}

#[test]
fn cancelled_drag_preserves_layout_and_outside_drop_requests_one_window() {
    let mut dock = dock();
    let original = dock.tree.clone();
    dock.begin_panel_drag(DockWindow::Main, INSPECTOR);
    dock.move_panel_drag(&DockWindow::Main, [-100.0, -100.0]);
    dock.cancel_panel_drag(&DockWindow::Main);
    assert_eq!(dock.tree, original);
    dock.begin_panel_drag(DockWindow::Main, INSPECTOR);
    assert_eq!(
        dock.finish_panel_drag(&DockWindow::Main, [-100.0, -100.0]),
        PanelDrop::CreateWindow(INSPECTOR.into())
    );
    assert!(dock.is_floating(INSPECTOR));
    assert_eq!(
        dock.finish_panel_drag(&DockWindow::Main, [-100.0, -100.0]),
        PanelDrop::None
    );
}

#[test]
fn layout_reset_cancels_a_capture_before_a_late_pointer_release() {
    let mut dock = dock();
    dock.begin_panel_drag(DockWindow::Main, INSPECTOR);
    dock.reset();
    assert_eq!(
        dock.finish_panel_drag(&DockWindow::Main, [-100.0, -100.0]),
        PanelDrop::None
    );
    assert!(!dock.is_floating(INSPECTOR));
}

#[test]
fn floating_drag_to_a_valid_leaf_requests_window_close_after_redocking() {
    let mut dock = dock();
    assert!(dock.float_panel(ASSETS));
    dock.resolve();
    let target = dock
        .layout
        .leaves
        .iter()
        .enumerate()
        .find_map(|(index, leaf)| {
            let x = leaf.rect.x + leaf.rect.w / 2.0;
            let y = leaf.rect.y + leaf.rect.h / 2.0;
            dock.hover_zone_for_panel(index, ASSETS, x, y)
                .map(|_| [x, y])
        })
        .expect("compatible asset drop target");
    let source = DockWindow::Floating(ASSETS.into());
    assert!(dock.begin_panel_drag(source.clone(), ASSETS));
    assert_eq!(
        dock.finish_panel_drag(&source, target),
        PanelDrop::Docked {
            close_window: Some(ASSETS.into())
        }
    );
    assert!(!dock.is_floating(ASSETS));
    assert!(dock.is_panel_mounted(ASSETS));
}
