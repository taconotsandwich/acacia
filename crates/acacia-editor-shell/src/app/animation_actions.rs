use acacia_editor::session::EditorCommandResult;
use slint::ComponentHandle;

use crate::EditorBridge;

use super::action_surface::ActionSurface;
use super::command_helpers::{asset_id_for_path, reveal_created_asset, run_command};
use super::ActionContext;
use acacia_editor::project_paths::unique_asset_stem;

pub(super) fn wire_animation_actions(surface: ActionSurface<'_>, context: &ActionContext) {
    let window = surface.main_window();
    let actions = surface.global::<crate::EditorActions>();
    let animation = surface.global::<crate::AnimationContract>();

    actions.on_create_animation_clip({
        let context = context.clone();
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
                    "Animation clip creation is unavailable: acacia-animation3d is not enabled"
                );
                return;
            }
            let assets = context.session().borrow().snapshot().assets;
            let name = unique_asset_stem(&assets, "animations", "AnimationClip");
            run_command(&context, &window, move |session| {
                let (result, path) = session.create_animation_clip(&name, 1.0, 30.0);
                let asset_id = path
                    .map(|path| asset_id_for_path(session, &path))
                    .unwrap_or_default();
                reveal_created_asset(session, result, "animations", &asset_id)
            });
        }
    });

    animation.on_animation_set_sample_rate({
        let context = context.clone();
        let weak = window.as_weak();
        move |value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let value = value.to_string();
            run_command(&context, &window, move |session| {
                let Some(view) = session.snapshot().animation_panel else {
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
                    "acacia.animation2d.animationclip2d" => {
                        session.animation_clip2d_set_sample_rate(&view.asset_id, &value)
                    }
                    "acacia.animation3d.animationclip3d" => {
                        session.animation_clip3d_set_sample_rate(&view.asset_id, &value)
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

    animation.on_animation_set_key_duration({
        let context = context.clone();
        let weak = window.as_weak();
        move |index, value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let value = value.to_string();
            run_command(&context, &window, move |session| {
                let Some(view) = session.snapshot().animation_panel else {
                    return EditorCommandResult::no_op(
                        "Select an animation clip asset to edit key duration.",
                        "animation",
                        Vec::new(),
                    );
                };
                if !view.editable || view.clip_kind != "acacia.animation2d.animationclip2d" {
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
                session.animation_clip2d_set_key_duration(&view.asset_id, key_index, &value)
            });
        }
    });
}
