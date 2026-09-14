#![cfg(feature = "editor-package-acacia-timeline")]

use std::cell::RefCell;
use std::rc::Rc;

use super::{console::push_console_error, floating_windows::FloatingWindows, RenderCoordinator};
use crate::MainWindow;
use acacia_editor::session::EditorSession;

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
