pub fn empty_doc(css_hrefs: Vec<String>) -> acacia_node::NodeAsset {
    let links = css_hrefs
        .into_iter()
        .map(|href| format!(r#"<link rel="stylesheet" href="{href}">"#))
        .collect::<String>();
    crate::test_support::document(&format!("<!DOCTYPE html><html><head>{links}</head><body></body></html>"))
}

pub fn build_test_state_on(
    world: &mut World,
    canvas: acacia_core::Entity,
    doc: &acacia_node::NodeAsset,
    key: Option<&str>,
) -> MountedUIInstance {
    build_canvas_state_from_doc(
        world,
        canvas,
        doc,
        key,
        UICanvasBuildConfig {
            mode: crate::canvas::RenderMode::ScreenSpaceOverlay,
            scale_mode: CanvasScaleMode::ConstantPixelSize,
            target_window: PRIMARY_WINDOW_ID,
            sort_layer: SortLayer::new(1),
            sort_order: SortOrder::new(0),
            target_camera: None,
            world_placement: None,
            reference_resolution: [960.0, 540.0],
            screen_match_mode: CanvasScreenMatchMode::MatchWidthOrHeight,
            match_width_or_height: 0.5,
            pixels_per_unit: 100.0,
            world_size: [1.0, 1.0],
            depth_test: true,
            face_camera: false,
            clock: acacia_core::ClockId::REAL,
        },
    )
}

pub fn build_test_state(doc: &acacia_node::NodeAsset, key: Option<&str>) -> (World, MountedUIInstance) {
    let mut world = World::new();
    let canvas = world.spawn();
    let state = build_test_state_on(&mut world, canvas, doc, key);
    (world, state)
}

pub fn changed_linked_document_replacement_reuses_key_and_requests_relative_css() {
    let original = empty_doc(vec!["old.css".to_string()]);
    let (mut world, mut state) = build_test_state(&original, Some("ui/menu.html"));
    state.pending_css_keys.clear();

    let changed = crate::test_support::document(
        r#"<!DOCTYPE html><html><head><link rel="stylesheet" href="theme.css"></head><body>changed</body></html>"#,
    );
    let _ = replace_canvas_state_document(&mut world, &mut state, &changed);

    assert_eq!(state.pending_css_keys, vec!["ui/theme.css".to_string()]);
    assert_eq!(state.external_css_keys, state.pending_css_keys);
    assert_eq!(state.document_key.as_deref(), Some("ui/menu.html"));
}
