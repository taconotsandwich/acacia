use crate::session::GraphEditing;
use acacia_editor::session::EditorCommandStatus;
use acacia_editor_host::session_thread::SessionHandle;
use acacia_ui::script::UiPresentationSnapshot;
use acacia_window::{WindowId, WindowInputFrames, WindowWheelUnit, Windows};

use super::Graph;
use crate::graph_surface::GraphSurfaceState;

impl Graph {
    pub fn keyboard(
        &mut self,
        frames: &WindowInputFrames,
        windows: Option<&Windows>,
        snapshot: &UiPresentationSnapshot,
        session: &SessionHandle,
    ) -> Option<Result<(), String>> {
        if let Some(result) = self.menus.keyboard(frames, session) {
            return Some(result);
        }
        if let Some((window, _)) = self.input.hovered {
            let window = WindowId(window);
            if let (Some(frame), Some(_)) = (frames.get(window), self.panel.as_ref()) {
                let travel = acacia_editor_ui::wheel::travel(frame, windows, window)[1];
                // Slint's context menu holds every pointer event, the wheel
                // included, while it is open.
                if self.menus.current != Some("graph-context")
                    && travel != 0.0
                    && self.input.capture.is_none()
                    && self.bounds[2] > 0.0
                    && self.bounds[3] > 0.0
                {
                    // Every line down zooms in a step, the way Slint's graph
                    // takes a wheel, whether or not its window has the keyboard
                    // or loses it in this frame.
                    let step = 1.12f32.powf(-travel / WindowWheelUnit::LINE);
                    return Some(self.zoom(session, step, self.input.cursor));
                }
            }
        }
        let focus = self.input.focus.as_ref()?;
        if !snapshot
            .documents()
            .iter()
            .any(|document| document.focused.get() == Some(focus.element))
        {
            return None;
        }
        let frame = frames.get(WindowId(focus.window))?;
        if !frame.focused() || frame.focus_lost() {
            return None;
        }
        let key = frame.key_transitions().iter().find(|key| {
            key.pressed
                && !key.modifiers.alt
                && matches!(
                    key.control_path.as_str(),
                    "Keyboard/Delete"
                        | "Keyboard/Backspace"
                        | "Keyboard/Space"
                        | "Keyboard/KeyF"
                        | "Keyboard/KeyA"
                        | "Keyboard/Escape"
                )
        })?;
        let command = key.modifiers.control || key.modifiers.meta;
        match key.control_path.as_str() {
            "Keyboard/Delete" | "Keyboard/Backspace" if !command => {
                let result = session
                    .command(|session| session.graphs_mut().delete_selected_graph_elements().0)?;
                // Slint drops this result (`graph_actions.rs` 107-118), so a
                // Delete with nothing selected says nothing.
                if result.status == EditorCommandStatus::NoOp {
                    return Some(Ok(()));
                }
                Some(acacia_editor_ui::actions::result(result))
            }
            "Keyboard/Space" if !command => {
                self.menus
                    .open_create(session, [self.bounds[2] / 2.0, self.bounds[3] / 2.0]);
                Some(Ok(()))
            }
            "Keyboard/KeyF" if !command => Some(self.frame_selection(session)),
            "Keyboard/KeyA" if command => Some(session.with_services(|services| {
                let elements = services.domain::<GraphSurfaceState>().selectable_elements();
                acacia_editor_ui::actions::result(
                    services
                        .session()
                        .borrow_mut()
                        .graphs_mut()
                        .select_graph_elements(elements, false),
                )
            })?),
            "Keyboard/Escape" => {
                self.input.cancel_capture();
                session.with_services(|services| {
                    services.domain::<GraphSurfaceState>().clear_pending_port()
                });
                Some(Ok(()))
            }
            _ => None,
        }
    }
}
