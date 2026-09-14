use super::*;
use acacia_editor::presentation::build::BuildPanel;

pub fn sync_build(window: &impl BridgeSurface, snapshot: &EditorPanelSnapshot) {
    set_build(&window.panel_surfaces(), snapshot);
}

pub(super) fn set_build(surfaces: &PanelSurfaces<'_>, snapshot: &EditorPanelSnapshot) {
    let panel = BuildPanel::from_snapshot(snapshot);
    let build = &surfaces.build;
    build.set_build_targets(vec_model(
        panel
            .targets
            .iter()
            .map(|target| SharedString::from(target.label))
            .collect(),
    ));
    build.set_build_target_ids(vec_model(
        panel
            .targets
            .iter()
            .map(|target| SharedString::from(target.token))
            .collect(),
    ));
    build.set_build_target_index(panel.selected_index);
    build.set_build_release_mode(panel.release);
    build.set_build_run_supported(panel.run_supported);
    build.set_build_window_error(panel.error.into());
    surfaces.bridge.set_can_open_build_window(
        acacia_editor::project_capabilities::editor_package_capabilities_for_project(
            std::path::Path::new(&snapshot.project_path),
        )
        .can_open_build_window,
    );
}
