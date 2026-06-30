use std::cell::RefCell;
use std::rc::Rc;

use acacia_editor::host::EditorHost;

use crate::MainWindow;

use super::viewport_preview::ViewportPreviewKey;
use super::{push_console_error, request_viewport_frames, REFLECT, VIEWPORT_SETTLE_FRAME_REQUESTS};

/// Re-serialize the editor's current authoring world and reload it into the
/// Viewport renderer so a world-affecting edit is visible immediately. No-op
/// while play mode is active, or before the renderer is registered (e.g. smoke
/// mode). The caller has already dropped its `host` borrow and the renderer is a
/// distinct cell, so this never double-borrows.
pub(super) fn reflect_world_to_viewport(window: &MainWindow, host: &Rc<RefCell<EditorHost>>) {
    // Clone the handles out so the REFLECT borrow is released before we touch the
    // renderer (avoids nesting the thread-local borrow under the renderer borrow).
    let Some((
        renderer,
        play_renderer,
        playing,
        scrubbing,
        viewport_frame_requests,
        game_view_frame_requests,
        active_viewport_preview_key,
    )) = REFLECT.with(|cell| {
        cell.borrow().as_ref().map(|handles| {
            (
                Rc::clone(&handles.renderer),
                Rc::clone(&handles.play_renderer),
                Rc::clone(&handles.playing),
                Rc::clone(&handles.scrubbing),
                Rc::clone(&handles.viewport_frame_requests),
                Rc::clone(&handles.game_view_frame_requests),
                Rc::clone(&handles.active_viewport_preview_key),
            )
        })
    })
    else {
        return;
    };
    if *playing.borrow() {
        return;
    }
    // A timeline scrub owns the viewport: never reload the authoring scene over the
    // previewed pose. The scrub-end handler clears `scrubbing` before it calls this
    // to restore the authored scene.
    if *scrubbing.borrow() {
        return;
    }
    // Bind the result so the `host` borrow is released before `push_console_error`
    // (which borrows `host` mutably) can run in an error arm.
    let world = host.borrow().service().to_node_file();
    let world = match world {
        Ok(world) => world,
        Err(err) => {
            push_console_error(
                window,
                host,
                format!("reflect serialize failed: {err}"),
                "editor",
            );
            return;
        }
    };
    let world_reload = renderer.borrow_mut().reload_world(&world).map(|()| {
        *active_viewport_preview_key.borrow_mut() = Some(ViewportPreviewKey::World);
    });
    let play_reload = play_renderer.borrow_mut().reload_runtime_world(&world);
    if let Err(err) = world_reload {
        push_console_error(
            window,
            host,
            format!("reflect reload failed: {err}"),
            "editor",
        );
    } else if let Err(err) = play_reload {
        push_console_error(
            window,
            host,
            format!("reflect game view reload failed: {err}"),
            "editor",
        );
    } else {
        request_viewport_frames(&viewport_frame_requests, VIEWPORT_SETTLE_FRAME_REQUESTS);
        request_viewport_frames(&game_view_frame_requests, VIEWPORT_SETTLE_FRAME_REQUESTS);
    }
}

/// Preview the selected timeline at scrub time `time` (seconds) by folding the
/// sampled transforms onto the authoring scene and loading the result into the
/// viewports -- the edit-time scrub preview (M4). Mirrors
/// [`reflect_world_to_viewport`]'s handle plumbing (pull the live renderers from
/// `REFLECT`) but loads a transient sampled scene instead of the authored one, and
/// never mutates editor state. Sets the shared `scrubbing` flag so the next render
/// ticks keep the previewed pose on screen rather than reflecting the authored
/// scene back over it; the scrub-end handler clears it.
///
/// Errors are intentionally swallowed: this runs once per pointer-move during a
/// drag, so a transient serialize/reload failure must not spam the console -- the
/// authored scene is restored (and any real error re-surfaced) on the next reflect
/// when the scrub ends.
#[cfg(feature = "editor-package-acacia-timeline")]
pub(super) fn preview_timeline_at(host: &Rc<RefCell<EditorHost>>, time: f32) {
    let Some((
        renderer,
        play_renderer,
        playing,
        scrubbing,
        viewport_frame_requests,
        game_view_frame_requests,
    )) = REFLECT.with(|cell| {
        cell.borrow().as_ref().map(|handles| {
            (
                Rc::clone(&handles.renderer),
                Rc::clone(&handles.play_renderer),
                Rc::clone(&handles.playing),
                Rc::clone(&handles.scrubbing),
                Rc::clone(&handles.viewport_frame_requests),
                Rc::clone(&handles.game_view_frame_requests),
            )
        })
    })
    else {
        return;
    };
    // Play mode owns the viewport; a scrub there is meaningless (and would fight
    // the simulation overlay), so ignore it.
    if *playing.borrow() {
        return;
    }
    let scene = match host.borrow().service().preview_timeline_scene(time) {
        Ok(scene) => scene,
        Err(_) => return,
    };
    *scrubbing.borrow_mut() = true;
    if renderer.borrow_mut().reload_world(&scene).is_ok() {
        request_viewport_frames(&viewport_frame_requests, VIEWPORT_SETTLE_FRAME_REQUESTS);
    }
    if play_renderer
        .borrow_mut()
        .reload_runtime_world(&scene)
        .is_ok()
    {
        request_viewport_frames(&game_view_frame_requests, VIEWPORT_SETTLE_FRAME_REQUESTS);
    }
}

#[cfg(not(feature = "editor-package-acacia-timeline"))]
pub(super) fn preview_timeline_at(_host: &Rc<RefCell<EditorHost>>, _time: f32) {}

/// End an in-progress timeline scrub: drop the `scrubbing` flag and reflect the
/// untouched authoring scene back into the viewports, so releasing the playhead
/// returns the preview to the editor's authoritative pose (M4). A no-op when no
/// scrub was in progress.
pub(super) fn end_timeline_scrub(window: &MainWindow, host: &Rc<RefCell<EditorHost>>) {
    let was_scrubbing = REFLECT.with(|cell| {
        cell.borrow().as_ref().map_or(false, |handles| {
            let mut flag = handles.scrubbing.borrow_mut();
            let prev = *flag;
            *flag = false;
            prev
        })
    });
    if was_scrubbing {
        // `scrubbing` is now false, so this reflect is no longer suppressed.
        reflect_world_to_viewport(window, host);
    }
}
