use std::cell::RefCell;
use std::rc::Rc;

use acacia_editor::host::EditorHost;
use acacia_editor::service::EditorCommandResult;
use slint::ComponentHandle;

use crate::{EditorBridge, MainWindow};

use super::super::command_helpers::run_command;

pub(super) fn wire_timeline_edit_actions(window: &MainWindow, host: &Rc<RefCell<EditorHost>>) {
    let bridge = window.global::<EditorBridge>();

    bridge.on_timeline_add_track({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&host, &window, move |service| {
                let Some(view) = service.snapshot().timeline_panel else {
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
                service.timeline_add_track(&view.asset_id, &name, "TransformPosition")
            });
        }
    });

    bridge.on_timeline_add_clip({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |track_id| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let track_id = track_id.to_string();
            run_command(&host, &window, move |service| {
                let Some(view) = service.snapshot().timeline_panel else {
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
                service.timeline_add_clip(&view.asset_id, &track_id, f64::from(start), 1.0)
            });
        }
    });

    bridge.on_timeline_remove_clip({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |track_id, clip_id| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let track_id = track_id.to_string();
            let clip_id = clip_id.to_string();
            run_command(&host, &window, move |service| {
                let Some(view) = service.snapshot().timeline_panel else {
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
                service.timeline_remove_clip(&view.asset_id, &track_id, &clip_id)
            });
        }
    });

    bridge.on_timeline_move_clip({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |track_id, clip_id, start| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let track_id = track_id.to_string();
            let clip_id = clip_id.to_string();
            run_command(&host, &window, move |service| {
                let Some(view) = service.snapshot().timeline_panel else {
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
                service.timeline_move_clip(&view.asset_id, &track_id, &clip_id, f64::from(start))
            });
        }
    });

    bridge.on_timeline_trim_clip({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |track_id, clip_id, start, duration| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let track_id = track_id.to_string();
            let clip_id = clip_id.to_string();
            run_command(&host, &window, move |service| {
                let Some(view) = service.snapshot().timeline_panel else {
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
                service.timeline_trim_clip(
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
