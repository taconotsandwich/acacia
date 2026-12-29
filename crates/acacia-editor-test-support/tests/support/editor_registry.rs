pub(crate) fn install(extra: impl FnOnce(&mut acacia_editor_protocol::EditorRegistry)) {
    acacia_editor_protocol::ensure_editor_registry_with(|_registry| {
        extra(_registry);
        #[cfg(all(unix, feature = "acacia-animation2d"))]
        acacia_animation2d_editor::register(_registry);
        #[cfg(all(unix, feature = "acacia-animation3d"))]
        acacia_animation3d_editor::register(_registry);
        #[cfg(all(unix, feature = "acacia-audio"))]
        acacia_audio_session_editor::register(_registry);
        #[cfg(all(unix, feature = "acacia-behavior"))]
        acacia_behavior_editor::register(_registry);
        #[cfg(all(unix, feature = "acacia-environment3d"))]
        acacia_environment_editor::register(_registry);
        #[cfg(all(unix, feature = "acacia-graph"))]
        acacia_graph_editor::register(_registry);
        #[cfg(all(unix, feature = "acacia-input"))]
        acacia_input_editor::register(_registry);
        #[cfg(all(unix, feature = "acacia-navigation2d"))]
        acacia_navigation2d_editor::register(_registry);
        #[cfg(all(unix, feature = "acacia-navigation3d"))]
        acacia_navigation3d_editor::register(_registry);
        #[cfg(all(unix, feature = "acacia-navigation"))]
        acacia_navigation_core_editor::register(_registry);
        #[cfg(all(unix, feature = "acacia-rendering2d"))]
        acacia_rendering2d_editor::register(_registry);
        #[cfg(all(unix, feature = "acacia-rendering3d"))]
        acacia_rendering3d_editor::register(_registry);
        #[cfg(all(unix, feature = "acacia-rendering"))]
        acacia_rendering_editor::register(_registry);
        #[cfg(all(unix, feature = "acacia-terrain2d"))]
        acacia_terrain2d_editor::register(_registry);
        #[cfg(all(unix, any(feature = "acacia-tilemap", feature = "acacia-tilemap3d")))]
        acacia_tilemap_editor::register(_registry);
        #[cfg(all(unix, feature = "acacia-tilemap"))]
        acacia_tilemap2d_editor::register(_registry);
        #[cfg(all(unix, feature = "acacia-tilemap3d"))]
        acacia_tilemap3d_editor::register(_registry);
        #[cfg(all(unix, feature = "acacia-timeline"))]
        acacia_timeline_editor::register(_registry);
        #[cfg(all(unix, feature = "acacia-tweening"))]
        acacia_tweening_editor::register(_registry);
        #[cfg(all(unix, feature = "acacia-ui"))]
        acacia_ui_editor::register(_registry);
        #[cfg(all(unix, feature = "acacia-window"))]
        acacia_window_editor::register(_registry);
    });
}
