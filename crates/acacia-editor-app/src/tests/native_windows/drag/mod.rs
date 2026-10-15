use super::*;
use acacia_editor::dock::controller::DockWindow;

#[test]
fn a_centre_drop_previews_the_whole_leaf_and_an_edge_drop_the_half_it_splits_off() {
    let leaf = [240.0, 0.0, 760.0, 540.0];
    assert_eq!(band(leaf, DropPosition::Center), leaf);
    assert_eq!(
        band(leaf, DropPosition::Edge(Side::Left)),
        [240.0, 0.0, 380.0, 540.0]
    );
    assert_eq!(
        band(leaf, DropPosition::Edge(Side::Right)),
        [620.0, 0.0, 380.0, 540.0]
    );
    assert_eq!(
        band(leaf, DropPosition::Edge(Side::Top)),
        [240.0, 0.0, 760.0, 270.0]
    );
    assert_eq!(
        band(leaf, DropPosition::Edge(Side::Bottom)),
        [240.0, 270.0, 760.0, 270.0]
    );
}

#[test]
fn the_preview_sits_on_its_leaf_in_the_dock_area_and_the_avatar_at_the_pointer() {
    let mut dock = DockState::new();
    dock.set_area_origin(0.0, 40.0);
    dock.set_area(1320.0, 800.0);
    dock.resolve();
    let window = [1320.0, 860.0];
    assert_eq!(preview(&dock), None);
    assert_eq!(avatar(&dock, window), None);

    let leaf = dock
        .layout()
        .leaves
        .iter()
        .map(|leaf| dock.leaf(leaf))
        .find(|leaf| leaf.tabs.iter().any(|tab| tab.panel_id == "graph"))
        .unwrap();
    assert!(dock.begin_panel_drag(DockWindow::Main, "graph"));
    // A point in the middle of the leaf's body adds the panel as a tab.
    let pointer = [
        leaf.x + leaf.w / 2.0,
        40.0 + leaf.y + 26.0 + (leaf.h - 26.0) / 2.0,
    ];
    dock.move_panel_drag(&DockWindow::Main, pointer);
    assert_eq!(preview(&dock), Some([leaf.x, leaf.y, leaf.w, leaf.h]));
    assert_eq!(
        avatar(&dock, window),
        Some(DockAvatar {
            panel: "graph".into(),
            title: "Graph".into(),
            pointer,
        })
    );

    // Outside the window there is no leaf to drop on and nothing to draw.
    dock.move_panel_drag(&DockWindow::Main, [1400.0, 300.0]);
    assert_eq!(preview(&dock), None);
    assert_eq!(avatar(&dock, window), None);
}
