use std::cell::RefCell;
use std::rc::Rc;

use super::{floating_windows::FloatingWindows, push_console_error, RenderCoordinator};
use crate::MainWindow;
use acacia_editor::session::EditorSession;

pub(super) fn reflect_world_to_viewport(
    window: &MainWindow,
    session: &Rc<RefCell<EditorSession>>,
    render: &RenderCoordinator,
    floating_windows: &FloatingWindows,
) {
    let result = render.reflect_authoring(&session.borrow());
    if let Err(error) = result {
        push_console_error(window, session, floating_windows, error, "editor");
    }
}

#[cfg(feature = "editor-package-acacia-timeline")]
pub(super) fn preview_timeline_at(
    session: &Rc<RefCell<EditorSession>>,
    render: &RenderCoordinator,
    time: f32,
) {
    render.preview_timeline_at(&session.borrow(), time);
}

#[cfg(feature = "editor-package-acacia-timeline")]
pub(super) fn end_timeline_scrub(
    window: &MainWindow,
    session: &Rc<RefCell<EditorSession>>,
    render: &RenderCoordinator,
    floating_windows: &FloatingWindows,
) -> bool {
    let ended = render.finish_timeline_scrub(&session.borrow());
    if let Some(error) = ended.restore_error {
        push_console_error(window, session, floating_windows, error, "editor");
    }
    ended.was_scrubbing
}
