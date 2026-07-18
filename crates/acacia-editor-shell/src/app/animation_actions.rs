use std::cell::RefCell;
use std::rc::Rc;

use acacia_editor::host::EditorHost;
use acacia_editor::service::EditorCommandResult;
use slint::ComponentHandle;

use crate::{EditorBridge, MainWindow};

use super::command_helpers::{asset_id_for_path, reveal_created_asset, run_command};
use super::project_paths::unique_asset_stem;

pub(super) fn wire_animation_actions(window: &MainWindow, host: &Rc<RefCell<EditorHost>>) {
    let bridge = window.global::<crate::EditorActions>();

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
}
