use acacia_editor::session::EditorCommandResult;
use slint::ComponentHandle;

use super::super::action_surface::ActionSurface;
use super::super::command_helpers::run_command;
use super::super::ActionContext;

pub(super) fn wire_timeline_edit_actions(surface: ActionSurface<'_>, context: &ActionContext) {
    let window = surface.main_window();
    let timeline = surface.global::<crate::TimelineContract>();

    timeline.on_timeline_add_track({
        let context = context.clone();
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&context, &window, move |session| {
                let Some(view) = session.snapshot().timeline_panel else {
                    return EditorCommandResult::no_op(
                        "Select a timeline to add a track.",
                        "timeline",
                        Vec::new(),
                    );
                };
                if !view.editable {
                    return EditorCommandResult::no_op(
                        "Selected animation clip is read-only in Timeline.",
                        "timeline",
                        Vec::new(),
                    );
                }
                let name = format!("Track {}", view.tracks.len() + 1);
                session.timeline_add_track(&view.asset_id, &name, "TransformPosition")
            });
        }
    });

    timeline.on_timeline_add_clip({
        let context = context.clone();
        let weak = window.as_weak();
        move |track_id| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let track_id = track_id.to_string();
            run_command(&context, &window, move |session| {
                let Some(view) = session.snapshot().timeline_panel else {
                    return EditorCommandResult::no_op(
                        "Select a timeline to add a clip.",
                        "timeline",
                        Vec::new(),
                    );
                };
                if !view.editable {
                    return EditorCommandResult::no_op(
                        "Selected animation clip is read-only in Timeline.",
                        "timeline",
                        Vec::new(),
                    );
                }
                let start = view
                    .clips
                    .iter()
                    .filter(|clip| clip.track_id == track_id)
                    .map(|clip| clip.start + clip.duration)
                    .fold(0.0_f32, f32::max);
                session.timeline_add_clip(&view.asset_id, &track_id, f64::from(start), 1.0)
            });
        }
    });

    timeline.on_timeline_remove_clip({
        let context = context.clone();
        let weak = window.as_weak();
        move |track_id, clip_id| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let track_id = track_id.to_string();
            let clip_id = clip_id.to_string();
            run_command(&context, &window, move |session| {
                let Some(view) = session.snapshot().timeline_panel else {
                    return EditorCommandResult::no_op(
                        "Select a timeline to remove a clip.",
                        "timeline",
                        Vec::new(),
                    );
                };
                if !view.editable {
                    return EditorCommandResult::no_op(
                        "Selected animation clip is read-only in Timeline.",
                        "timeline",
                        Vec::new(),
                    );
                }
                session.timeline_remove_clip(&view.asset_id, &track_id, &clip_id)
            });
        }
    });

    timeline.on_timeline_move_clip({
        let context = context.clone();
        let weak = window.as_weak();
        move |track_id, clip_id, start| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let track_id = track_id.to_string();
            let clip_id = clip_id.to_string();
            run_command(&context, &window, move |session| {
                let Some(view) = session.snapshot().timeline_panel else {
                    return EditorCommandResult::no_op(
                        "Select a timeline to move a clip.",
                        "timeline",
                        Vec::new(),
                    );
                };
                if !view.editable {
                    return EditorCommandResult::no_op(
                        "Selected animation clip is read-only in Timeline.",
                        "timeline",
                        Vec::new(),
                    );
                }
                session.timeline_move_clip(&view.asset_id, &track_id, &clip_id, f64::from(start))
            });
        }
    });

    timeline.on_timeline_trim_clip({
        let context = context.clone();
        let weak = window.as_weak();
        move |track_id, clip_id, start, duration| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let track_id = track_id.to_string();
            let clip_id = clip_id.to_string();
            run_command(&context, &window, move |session| {
                let Some(view) = session.snapshot().timeline_panel else {
                    return EditorCommandResult::no_op(
                        "Select a timeline to trim a clip.",
                        "timeline",
                        Vec::new(),
                    );
                };
                if !view.editable {
                    return EditorCommandResult::no_op(
                        "Selected animation clip is read-only in Timeline.",
                        "timeline",
                        Vec::new(),
                    );
                }
                session.timeline_trim_clip(
                    &view.asset_id,
                    &track_id,
                    &clip_id,
                    f64::from(start),
                    f64::from(duration),
                )
            });
        }
    });
}
