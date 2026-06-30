use std::cell::RefCell;
use std::rc::Rc;

use acacia_editor::host::EditorHost;
use acacia_editor::service::EditorCommandResult;
use slint::ComponentHandle;

use crate::{EditorBridge, MainWindow};

use super::command_helpers::{asset_id_for_path, reveal_created_asset, run_command};
use super::project_paths::unique_asset_stem;
use super::viewport_reflect::{end_timeline_scrub, preview_timeline_at};

pub(super) fn wire_timeline_actions(window: &MainWindow, host: &Rc<RefCell<EditorHost>>) {
    let bridge = window.global::<EditorBridge>();

    bridge.on_create_animation_clip({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            if !window
                .global::<EditorBridge>()
                .get_can_create_animation_clip()
            {
                tracing::warn!(
                    "Animation clip creation is unavailable: acacia-animation is not enabled"
                );
                return;
            }
            let assets = host.borrow().service().snapshot().assets;
            let name = unique_asset_stem(&assets, "animations", "AnimationClip");
            run_command(&host, &window, move |service| {
                let (result, path) = service.create_animation_clip(&name, 1.0, 30.0);
                let asset_id = path
                    .map(|path| asset_id_for_path(service, &path))
                    .unwrap_or_default();
                reveal_created_asset(service, result, "animations", &asset_id)
            });
        }
    });

    bridge.on_create_timeline({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            if !window.global::<EditorBridge>().get_can_create_timeline() {
                tracing::warn!("Timeline creation is unavailable: acacia-timeline is not enabled");
                return;
            }
            let assets = host.borrow().service().snapshot().assets;
            let name = unique_asset_stem(&assets, "timelines", "Timeline");
            run_command(&host, &window, move |service| {
                let (result, path) = service.create_timeline(&name, 5.0);
                let asset_id = path
                    .map(|path| asset_id_for_path(service, &path))
                    .unwrap_or_default();
                reveal_created_asset(service, result, "timelines", &asset_id)
            });
        }
    });

    bridge.on_animation_set_sample_rate({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let value = value.to_string();
            run_command(&host, &window, move |service| {
                let Some(view) = service.snapshot().animation_panel else {
                    return EditorCommandResult::no_op(
                        "Select an animation clip asset to edit sample rate.",
                        "animation",
                        Vec::new(),
                    );
                };
                if !view.editable {
                    return EditorCommandResult::no_op(
                        "Selected animation context is read-only.",
                        "animation",
                        Vec::new(),
                    );
                }
                match view.clip_kind.as_str() {
                    "AnimationClip2D" => {
                        service.animation_clip2d_set_sample_rate(&view.asset_id, &value)
                    }
                    "AnimationClip3D" => {
                        service.animation_clip3d_set_sample_rate(&view.asset_id, &value)
                    }
                    _ => EditorCommandResult::no_op(
                        "Selected animation clip kind has no sample-rate editor.",
                        "animation",
                        Vec::new(),
                    ),
                }
            });
        }
    });

    bridge.on_animation_set_key_duration({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |index, value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let value = value.to_string();
            run_command(&host, &window, move |service| {
                let Some(view) = service.snapshot().animation_panel else {
                    return EditorCommandResult::no_op(
                        "Select an animation clip asset to edit key duration.",
                        "animation",
                        Vec::new(),
                    );
                };
                if !view.editable || view.clip_kind != "AnimationClip2D" {
                    return EditorCommandResult::no_op(
                        "Selected animation context is read-only.",
                        "animation",
                        Vec::new(),
                    );
                }
                let Ok(key_index) = usize::try_from(index) else {
                    return EditorCommandResult::no_op(
                        "Select an animation key to edit duration.",
                        "animation",
                        Vec::new(),
                    );
                };
                service.animation_clip2d_set_key_duration(&view.asset_id, key_index, &value)
            });
        }
    });

    // Timeline authoring. Each action targets the selected timeline; the asset id
    // is resolved from the snapshot inside the command closure so Slint callbacks
    // carry only track/clip ids and times.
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
                // Append after the track's last clip so the new clip does not
                // land on top of an existing one.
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

    // Edit-time scrub preview. Dragging the playhead samples the selected
    // timeline and folds transforms onto the viewport preview scene without
    // mutating editor state. Releasing restores the authored scene.
    bridge.on_timeline_scrub({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |time| {
            if weak.upgrade().is_none() {
                return;
            }
            preview_timeline_at(&host, time);
        }
    });

    bridge.on_timeline_scrub_end({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            end_timeline_scrub(&window, &host);
        }
    });
}
