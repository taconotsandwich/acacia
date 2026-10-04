//! What the main window draws while a tab drag is under way, as the drag
//! overlay of Slint's `editor_workspace.slint` intends: a band over the hovered
//! leaf where the panel would land, and the panel's avatar at the pointer.

use acacia_editor::dock::{
    controller::DockState,
    model::{DropPosition, Side},
};
use acacia_editor_ui::dock::DockAvatar;

/// The band over the hovered leaf, in the dock area's coordinates: the whole
/// leaf for a drop that adds a tab, and the half on that side for a drop that
/// splits the leaf.
pub(super) fn preview(dock: &DockState) -> Option<[f32; 4]> {
    let drag = dock.panel_drag()?;
    let (_, zone) = drag.target?;
    let [x, y, w, h] = drag.target_rect?;
    let origin = dock.area_origin();
    Some(band([x - origin.0, y - origin.1, w, h], zone))
}

fn band([x, y, w, h]: [f32; 4], zone: DropPosition) -> [f32; 4] {
    match zone {
        DropPosition::Center => [x, y, w, h],
        DropPosition::Edge(Side::Left) => [x, y, w / 2.0, h],
        DropPosition::Edge(Side::Right) => [x + w / 2.0, y, w / 2.0, h],
        DropPosition::Edge(Side::Top) => [x, y, w, h / 2.0],
        DropPosition::Edge(Side::Bottom) => [x, y + h / 2.0, w, h / 2.0],
    }
}

/// The dragged panel and its title at the pointer, in the main window's
/// coordinates, while the pointer is inside that window of logical `size`:
/// outside it, the window shows nothing of the drag, as Slint's does.
pub(super) fn avatar(dock: &DockState, size: [f32; 2]) -> Option<DockAvatar> {
    let drag = dock.panel_drag()?;
    let [x, y] = drag.position;
    if !(0.0..size[0]).contains(&x) || !(0.0..size[1]).contains(&y) {
        return None;
    }
    Some(DockAvatar {
        panel: drag.panel.clone(),
        title: dock.title_for(&drag.panel),
        pointer: drag.position,
    })
}

#[cfg(test)]
mod tests {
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
}
