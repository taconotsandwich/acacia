pub(crate) fn install() {
    static INSTALL: std::sync::Once = std::sync::Once::new();
    INSTALL.call_once(|| {
        let mut registry = acacia_editor_protocol::EditorRegistry::default();
        #[cfg(feature = "shell-overlays")]
        acacia_editor_app::register(&mut registry);
        #[cfg(all(unix, feature = "acacia-animation2d"))]
        acacia_animation2d_editor::register(&mut registry);
        #[cfg(all(unix, feature = "acacia-animation3d"))]
        acacia_animation3d_editor::register(&mut registry);
        #[cfg(all(unix, feature = "acacia-audio"))]
        acacia_audio_session_editor::register(&mut registry);
        #[cfg(all(unix, feature = "acacia-behavior"))]
        acacia_behavior_editor::register(&mut registry);
        #[cfg(all(unix, feature = "acacia-environment3d"))]
        acacia_environment3d_editor::register(&mut registry);
        #[cfg(all(unix, feature = "acacia-graph"))]
        acacia_graph_editor::register(&mut registry);
        #[cfg(all(unix, feature = "acacia-input"))]
        acacia_input_editor::register(&mut registry);
        #[cfg(all(unix, feature = "acacia-navigation2d"))]
        acacia_navigation2d_editor::register(&mut registry);
        #[cfg(all(unix, feature = "acacia-navigation3d"))]
        acacia_navigation3d_editor::register(&mut registry);
        #[cfg(all(unix, any(feature = "acacia-navigation2d", feature = "acacia-navigation3d")))]
        acacia_navigation_core_editor::register(&mut registry);
        #[cfg(all(unix, feature = "acacia-rendering2d"))]
        acacia_rendering2d_editor::register(&mut registry);
        #[cfg(all(unix, any(feature = "acacia-rendering3d", feature = "world-view-tests")))]
        acacia_rendering3d_editor::register(&mut registry);
        #[cfg(all(unix, feature = "acacia-rendering"))]
        acacia_rendering_editor::register(&mut registry);
        #[cfg(all(unix, feature = "acacia-terrain2d"))]
        acacia_terrain_editor::register(&mut registry);
        #[cfg(all(unix, feature = "acacia-tilemap"))]
        acacia_tilemap2d_editor::register(&mut registry);
        #[cfg(all(unix, feature = "acacia-tilemap3d"))]
        acacia_tilemap_editor::register(&mut registry);
        #[cfg(all(unix, feature = "acacia-timeline"))]
        acacia_timeline_editor::register(&mut registry);
        #[cfg(all(unix, feature = "acacia-tweening"))]
        acacia_tweening_editor::register(&mut registry);
        #[cfg(all(unix, feature = "acacia-ui"))]
        acacia_ui_editor::register(&mut registry);
        #[cfg(all(unix, feature = "acacia-window"))]
        acacia_window_editor::register(&mut registry);
        acacia_editor_protocol::install_editor_registry(registry);
    });
}
