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
#[path = "../tests/native_windows/drag/mod.rs"]
mod tests;
