use acacia_core::WindowId;
use acacia_editor::dock::controller::DockWindow;
use acacia_editor_host::editor_services::EditorServices;
use acacia_editor_ui::dock::DockAction;
use acacia_window::{PRIMARY_WINDOW_ID, WindowState};

#[cfg(test)]
#[path = "../tests/native_windows/actions/mod.rs"]
mod tests;

pub(super) fn translate(
    action: &mut DockAction,
    source: u64,
    windows: &std::collections::BTreeMap<WindowId, WindowState>,
) {
    let position = match action {
        DockAction::BeginPanelDrag { position, .. }
        | DockAction::MovePanelDrag(position)
        | DockAction::FinishPanelDrag(position) => position,
        _ => return,
    };
    let translated = windows
        .get(&acacia_core::engine::window_id_from_raw(source))
        .and_then(|source| source.point_to(windows.get(&PRIMARY_WINDOW_ID)?, *position));
    if let Some(translated) = translated {
        *position = translated;
    } else {
        // A compositor without desktop coordinates still supports explicit redock.
        // Cancel instead of interpreting another window's coordinates as the main one's.
        *action = DockAction::CancelPanelDrag;
    }
}

pub(super) fn apply(services: &EditorServices, owner: &DockWindow, action: DockAction) -> bool {
    let mut dock = services.dock().borrow_mut();
    let save = match action {
        DockAction::Select(panel) => {
            dock.open_or_select_panel(&panel);
            true
        }
        DockAction::Toggle(panel) => {
            dock.toggle_panel(&panel);
            true
        }
        DockAction::Float(panel) => {
            dock.float_panel(&panel);
            true
        }
        DockAction::Redock(panel) => {
            dock.close_floating_window(&panel);
            true
        }
        DockAction::Reset => {
            dock.reset();
            true
        }
        DockAction::BeginPanelDrag { panel, position } => {
            dock.begin_panel_drag(owner.clone(), &panel);
            dock.move_panel_drag(owner, position);
            false
        }
        DockAction::MovePanelDrag(position) => {
            dock.move_panel_drag(owner, position);
            false
        }
        DockAction::FinishPanelDrag(position) => {
            dock.finish_panel_drag(owner, position) != acacia_editor::dock::controller::PanelDrop::None
        }
        DockAction::CancelPanelDrag => {
            dock.cancel_panel_drag(owner);
            false
        }
        DockAction::BeginSplitterDrag { index, cursor } => {
            dock.begin_splitter_drag(index, cursor);
            false
        }
        DockAction::MoveSplitterDrag(cursor) => {
            dock.update_splitter_drag(cursor);
            false
        }
        DockAction::FinishSplitterDrag => dock.finish_splitter_drag(),
    };
    dock.resolve();
    save
}
