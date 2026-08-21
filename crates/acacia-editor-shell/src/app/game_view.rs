use crate::{GameViewContract, MainWindow};
use slint::ComponentHandle;

use super::action_surface::ActionSurface;
use super::game_view_metrics::{
    game_view_profile, game_view_profile_labels, game_view_render_metrics,
    panel_point_to_buffer_px, ViewportSurfaceMetrics,
};
use super::model_helpers::string_model;

pub(super) fn seed_game_view_profiles(game_view: &GameViewContract) {
    let index = if game_view_profile(game_view.get_game_view_profile_index()).is_some() {
        game_view.get_game_view_profile_index()
    } else {
        0
    };
    let profile = game_view_profile(index).expect("startup Game View profile must exist");
    game_view.set_game_view_profiles(string_model(game_view_profile_labels()));
    game_view.set_game_view_profile_index(index);
    game_view.set_game_view_profile_aspect(profile.target.aspect());
}

pub(super) fn set_game_view_profile(game_view: &GameViewContract, index: i32) {
    let Some(profile) = game_view_profile(index) else {
        return;
    };
    game_view.set_game_view_profile_index(index);
    game_view.set_game_view_profile_aspect(profile.target.aspect());
}

pub(super) fn wire_game_view_actions(surface: ActionSurface<'_>) {
    let window = surface.main_window();
    let game_view = surface.global::<GameViewContract>();
    game_view.on_set_game_view_profile({
        let weak = window.as_weak();
        move |index| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let game_view = window.global::<GameViewContract>();
            set_game_view_profile(&game_view, index);
        }
    });
}

/// Map a pointer position on the Game View panel to the play render buffer's
/// pixel space -- the coordinate system `set_viewport_size` reports to gameplay
/// as the screen size. Falls back to the raw position when the panel has no
/// usable size yet.
pub(super) fn game_view_point_to_buffer_px(window: &MainWindow, x: f32, y: f32) -> (f32, f32) {
    let game_view = window.global::<GameViewContract>();
    let scale = window.window().scale_factor();
    let panel_w = game_view.get_game_view_px_width();
    let panel_h = game_view.get_game_view_px_height();
    let surface = ViewportSurfaceMetrics::from_logical(panel_w, panel_h, scale);
    match game_view_render_metrics(surface, game_view.get_game_view_profile_index(), scale) {
        Some(buffer) => panel_point_to_buffer_px(
            panel_w,
            panel_h,
            scale,
            buffer.surface.device_width,
            buffer.surface.device_height,
            x,
            y,
        ),
        None => (x, y),
    }
}
