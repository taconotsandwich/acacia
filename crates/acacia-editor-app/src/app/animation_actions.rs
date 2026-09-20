use slint::ComponentHandle;

use crate::EditorBridge;

use super::action_surface::ActionSurface;
use super::command_helpers::run_command;
use super::ActionContext;
use acacia_editor::session::AssetCreation;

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
            run_command(&context, &window, |session| {
                session.create_and_select_asset(AssetCreation::AnimationClip)
            });
        }
    });

    animation.on_animation_set_sample_rate({
        let context = context.clone();
        let weak = window.as_weak();
        move |stamp, value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&context, &window, |session| {
                session.edit_animation_sample_rate(stamp.as_str(), value.as_str())
            });
        }
    });
    animation.on_animation_set_key_duration({
        let context = context.clone();
        let weak = window.as_weak();
        move |stamp, value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&context, &window, |session| {
                session.edit_animation_key_duration(stamp.as_str(), value.as_str())
            });
        }
    });
    animation.on_animation_select_key({
        let context = context.clone();
        let weak = window.as_weak();
        move |index| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let Ok(index) = usize::try_from(index) else {
                return;
            };
            let selection = context.session().borrow_mut().select_animation_key(index);
            present_selection(&window, &context, &selection);
        }
    });
    animation.on_animation_scrub({
        let context = context.clone();
        let weak = window.as_weak();
        move |time| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let selection = context.session().borrow_mut().scrub_animation(time);
            present_selection(&window, &context, &selection);
        }
    });
}

fn present_selection(
    window: &crate::MainWindow,
    context: &ActionContext,
    selection: &acacia_editor::presentation::animation::AnimationSelection,
) {
    crate::dock::sinks::sync_animation_selection(
        &window.global::<crate::AnimationContract>(),
        selection,
    );
    context.ui().floating_windows().for_each(|floating| {
        crate::dock::sinks::sync_animation_selection(
            &floating.global::<crate::AnimationContract>(),
            selection,
        );
    });
}
