use acacia_editor::{
    session::{EditorCommandErrorKind, EditorCommandResult, EditorRefreshHint, EditorSession},
    state::TimelinePanelView,
};
use slint::{ComponentHandle, SharedString};
use std::rc::Rc;

use super::{super::action_surface::ActionSurface, run_command, ActionContext};
use crate::MainWindow;

enum Command {
    Add {
        revision: SharedString,
        parent: SharedString,
        kind: SharedString,
        placement: SharedString,
        at: SharedString,
    },
    Remove {
        revision: SharedString,
        clip: SharedString,
    },
    Move {
        revision: SharedString,
        parent: SharedString,
        clip: SharedString,
        at: f32,
    },
}

pub(super) fn wire(surface: ActionSurface<'_>, context: &ActionContext) {
    let context = context.clone();
    install(surface, move |window, command| {
        run_command(&context, window, move |session| apply(session, command));
    });
}

fn install(surface: ActionSurface<'_>, dispatch: impl Fn(&MainWindow, Command) + 'static) {
    let window = surface.main_window();
    let timeline = surface.global::<crate::TimelineContract>();
    let dispatch = Rc::new(dispatch);
    timeline.on_tween_add_clip({
        let dispatch = dispatch.clone();
        let weak = window.as_weak();
        move |revision, parent, kind, placement, at| {
            if let Some(window) = weak.upgrade() {
                dispatch(
                    &window,
                    Command::Add {
                        revision,
                        parent,
                        kind,
                        placement,
                        at,
                    },
                );
            }
        }
    });
    timeline.on_tween_remove_clip({
        let dispatch = dispatch.clone();
        let weak = window.as_weak();
        move |revision, clip| {
            if let Some(window) = weak.upgrade() {
                dispatch(&window, Command::Remove { revision, clip });
            }
        }
    });
    timeline.on_tween_move_clip({
        let weak = window.as_weak();
        move |revision, parent, clip, at| {
            if let Some(window) = weak.upgrade() {
                dispatch(
                    &window,
                    Command::Move {
                        revision,
                        parent,
                        clip,
                        at,
                    },
                );
            }
        }
    });
}

fn apply(session: &mut EditorSession, command: Command) -> EditorCommandResult {
    match command {
        Command::Add {
            revision,
            parent,
            kind,
            placement,
            at,
        } => {
            let Some(view) = current(session, &revision) else {
                return stale();
            };
            if !view.tracks.iter().any(|track| track.id == parent.as_str()) {
                return stale();
            }
            let Some(parent) = index(&parent) else {
                return stale();
            };
            let at = if placement == "Insert" {
                match at.parse::<f64>() {
                    Ok(at) if at.is_finite() && at >= 0. => at,
                    _ => {
                        return EditorCommandResult::failed(
                            "Insert offset must be a finite, nonnegative number of seconds.",
                            "tween",
                            EditorCommandErrorKind::Validation,
                            Vec::new(),
                        )
                    }
                }
            } else {
                0.
            };
            session.tween_compose(&view.asset_id, parent, &kind, &placement, at)
        }
        Command::Remove { revision, clip } => {
            let Some(view) = current(session, &revision) else {
                return stale();
            };
            if !view.clips.iter().any(|item| item.id == clip.as_str()) {
                return stale();
            }
            let Some(clip) = index(&clip) else {
                return stale();
            };
            session.tween_remove_clip(&view.asset_id, clip)
        }
        Command::Move {
            revision,
            parent,
            clip,
            at,
        } => {
            let Some(view) = current(session, &revision) else {
                return stale();
            };
            if !view
                .clips
                .iter()
                .any(|item| item.id == clip.as_str() && item.track_id == parent.as_str())
            {
                return stale();
            }
            let (Some(parent), Some(clip)) = (index(&parent), index(&clip)) else {
                return stale();
            };
            session.tween_move_clip(&view.asset_id, clip, parent, f64::from(at))
        }
    }
}

fn current(session: &EditorSession, revision: &str) -> Option<TimelinePanelView> {
    session
        .snapshot()
        .timeline_panel
        .filter(|view| view.is_tween && view.revision == revision)
}

fn index(label: &str) -> Option<usize> {
    label.rsplit_once('#')?.1.parse().ok()
}

fn stale() -> EditorCommandResult {
    EditorCommandResult::no_op(
        "The tween changed. Select a clip in the refreshed view.",
        "tween",
        vec![EditorRefreshHint::Assets, EditorRefreshHint::Inspector],
    )
}

#[cfg(test)]
mod tests;
