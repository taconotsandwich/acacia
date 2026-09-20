use super::*;
use acacia_editor_host::game_view_metrics::{game_view_profile, game_view_profile_labels};

pub fn sync_game_view_profile(window: &impl BridgeSurface, snapshot: &EditorPanelSnapshot) {
    let surfaces = window.panel_surfaces();
    set_game_view_profile(&surfaces, snapshot);
}

pub(super) fn set_game_view_profile(surfaces: &PanelSurfaces<'_>, snapshot: &EditorPanelSnapshot) {
    let index = snapshot.presentation.game_view.profile_index;
    let Some(profile) = game_view_profile(index) else {
        return;
    };
    let view = surfaces.game_view();
    view.set_game_view_profiles(slint::ModelRc::new(slint::VecModel::from(
        game_view_profile_labels()
            .into_iter()
            .map(slint::SharedString::from)
            .collect::<Vec<_>>(),
    )));
    view.set_game_view_profile_index(index);
    view.set_game_view_profile_aspect(profile.target.aspect());
}
