use super::*;
#[test]
fn resize_finishes_once_and_layout_replacement_discards_capture() {
    let mut dock = DockState::new();
    dock.set_area(1200.0, 800.0);
    dock.resolve();
    dock.begin_splitter_drag(0, 300.0);
    dock.resolve();
    dock.update_splitter_drag(400.0);
    assert!(dock.finish_splitter_drag());
    assert!(!dock.finish_splitter_drag());
    dock.begin_splitter_drag(0, 300.0);
    dock.toggle_panel(crate::panels::INSPECTOR);
    dock.resolve();
    dock.update_splitter_drag(400.0);
    assert!(!dock.finish_splitter_drag());
}
