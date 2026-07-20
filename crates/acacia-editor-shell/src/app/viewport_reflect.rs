use std::cell::RefCell;
use std::rc::Rc;

use acacia_editor::session::EditorSession;

use crate::MainWindow;

use super::floating_windows::FloatingWindows;
use super::push_console_error;
use super::RenderCoordinator;

/// Re-serialize the editor's current authoring world and reload it into the
/// context-owned Viewport renderer so a world-affecting edit is visible
/// immediately. No-op while play mode or a timeline scrub owns the viewport.
/// The caller has already dropped its session borrow, so this never
/// double-borrows.
pub(super) fn reflect_world_to_viewport(
    window: &MainWindow,
    session: &Rc<RefCell<EditorSession>>,
    render: &RenderCoordinator,
    floating_windows: &FloatingWindows,
) {
    if session.borrow().play_session_state().is_active() {
        return;
    }
    // A timeline scrub owns the viewport: never reload the authoring scene over the
    // previewed pose. The scrub-end handler clears `scrubbing` before it calls this
    // to restore the authored scene.
    if render.timeline_scrub_active() {
        return;
    }
    // Bind the result so the session borrow is released before error reporting.
    let world = session.borrow().to_node_file();
    let world = match world {
        Ok(world) => world,
        Err(err) => {
            push_console_error(
                window,
                session,
                floating_windows,
                format!("reflect serialize failed: {err}"),
                "editor",
            );
            return;
        }
    };
    if let Err(err) = render.reload_authoring_world(&world) {
        push_console_error(window, session, floating_windows, err, "editor");
    }
}

/// Preview the selected timeline at scrub time `time` (seconds) by folding the
/// sampled transforms onto the authoring scene and loading the result into the
/// viewports -- the edit-time scrub preview (M4). Mirrors
/// [`reflect_world_to_viewport`]'s coordinator plumbing but loads a transient
/// sampled scene instead of the authored one, and never mutates editor state.
/// Sets the shared `scrubbing` flag so the next render
/// ticks keep the previewed pose on screen rather than reflecting the authored
/// scene back over it; the scrub-end handler clears it.
///
/// Errors are intentionally swallowed: this runs once per pointer-move during a
/// drag, so a transient serialize/reload failure must not spam the console -- the
/// authored scene is restored (and any real error re-surfaced) on the next reflect
/// when the scrub ends.
#[cfg(feature = "editor-package-acacia-timeline")]
pub(super) fn preview_timeline_at(
    session: &Rc<RefCell<EditorSession>>,
    render: &RenderCoordinator,
    time: f32,
) {
    // Play mode owns the viewport; a scrub there is meaningless (and would fight
    // the simulation overlay), so ignore it.
    if session.borrow().play_session_state().is_active() {
        return;
    }
    let scene = match session.borrow().preview_timeline_scene(time) {
        Ok(scene) => scene,
        Err(_) => return,
    };
    render.preview_timeline_world(&scene);
}

/// End an in-progress timeline scrub: drop the `scrubbing` flag and reflect the
/// untouched authoring scene back into the viewports, so releasing the playhead
/// returns the preview to the editor's authoritative pose (M4). A no-op when no
/// scrub was in progress.
#[cfg(feature = "editor-package-acacia-timeline")]
pub(super) fn end_timeline_scrub(
    window: &MainWindow,
    session: &Rc<RefCell<EditorSession>>,
    render: &RenderCoordinator,
    floating_windows: &FloatingWindows,
) -> bool {
    finish_timeline_scrub(window, session, render, floating_windows)
}

#[cfg(feature = "editor-package-acacia-timeline")]
pub(super) fn finish_timeline_scrub(
    window: &MainWindow,
    session: &Rc<RefCell<EditorSession>>,
    render: &RenderCoordinator,
    floating_windows: &FloatingWindows,
) -> bool {
    let was_scrubbing = render.end_timeline_scrub();
    if was_scrubbing {
        // `scrubbing` is now false, so this reflect is no longer suppressed.
        reflect_world_to_viewport(window, session, render, floating_windows);
    }
    was_scrubbing
}
