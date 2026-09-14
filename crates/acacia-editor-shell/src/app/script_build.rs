use super::floating_windows::FloatingWindows;
use super::surface_sync::sync_hints_surfaces;
use crate::MainWindow;
use acacia_editor::play::{ScriptReloadMode, ScriptReloadResult};
use acacia_editor::session::{EditorRefreshHint, EditorSession};
use acacia_editor_host::thumbnails::ThumbnailCache;
use std::cell::RefCell;
use std::rc::Rc;

pub(super) fn reload_visible_play_scripts(
    window: &MainWindow,
    session: &Rc<RefCell<EditorSession>>,
    floating_windows: &FloatingWindows,
    thumbnails: &ThumbnailCache<slint::Image>,
) -> Result<ScriptReloadResult, String> {
    let result = acacia_editor_host::script_build::reload_play_scripts(&mut session.borrow_mut());
    sync_script_reload_surfaces(window, session, floating_windows, thumbnails);
    result
}

pub(super) fn script_reload_mode_label(mode: ScriptReloadMode) -> &'static str {
    match mode {
        ScriptReloadMode::Patch => "Patch",
        ScriptReloadMode::Full => "Full",
    }
}

fn sync_script_reload_surfaces(
    window: &MainWindow,
    session: &Rc<RefCell<EditorSession>>,
    floating_windows: &FloatingWindows,
    thumbnails: &ThumbnailCache<slint::Image>,
) {
    let snapshot = session.borrow().snapshot();
    sync_hints_surfaces(
        window,
        &snapshot,
        &[
            EditorRefreshHint::Console,
            EditorRefreshHint::Project,
            EditorRefreshHint::Inspector,
        ],
        floating_windows,
        thumbnails,
    );
}
