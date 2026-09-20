use crate::GameViewContract;
use slint::ComponentHandle;

use super::action_surface::{ActionSurface, SurfaceHandle};
use super::ActionContext;
use acacia_editor_host::game_view_metrics::panel_point_to_buffer_px;

pub(super) fn wire_game_view_actions(surface: ActionSurface<'_>, context: &ActionContext) {
    let weak = surface.main_window().as_weak();
    let context = context.clone();
    surface
        .global::<GameViewContract>()
        .on_set_game_view_profile(move |index| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            if context
                .render()
                .set_game_view_profile(&mut context.session().borrow_mut(), index)
            {
                let snapshot = context.session().borrow().snapshot();
                crate::dock::sinks::sync_game_view_profile(&window, &snapshot);
                context.ui().floating_windows().for_each(|floating| {
                    crate::dock::sinks::sync_game_view_profile(floating, &snapshot)
                });
            }
        });
}

/// Pointer coordinates belong to the window that emitted them. Map them to
/// the actual presented buffer, including its letterboxing.
pub(super) fn game_view_point_to_buffer_px(
    surface: &SurfaceHandle,
    buffer: (u32, u32),
    x: f32,
    y: f32,
) -> (f32, f32) {
    let geometry = match surface {
        SurfaceHandle::Main(weak) => weak.upgrade().map(|window| {
            let view = window.global::<GameViewContract>();
            (
                view.get_game_view_px_width(),
                view.get_game_view_px_height(),
                window.window().scale_factor(),
            )
        }),
        SurfaceHandle::Floating(weak) => weak.upgrade().map(|window| {
            let view = window.global::<GameViewContract>();
            (
                view.get_game_view_px_width(),
                view.get_game_view_px_height(),
                window.window().scale_factor(),
            )
        }),
    };
    match geometry {
        Some((width, height, scale)) if width >= 1.0 && height >= 1.0 => {
            panel_point_to_buffer_px(width, height, scale, buffer.0, buffer.1, x, y)
        }
        _ => (x, y),
    }
}
