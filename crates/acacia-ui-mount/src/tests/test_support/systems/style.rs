pub fn empty_doc(css_hrefs: Vec<String>) -> crate::CompiledUiDocument {
    let links = css_hrefs
        .into_iter()
        .map(|href| format!(r#"<link rel="stylesheet" href="{href}">"#))
        .collect::<String>();
    crate::test_support::document(&format!("<html><head>{links}</head><body></body></html>"))
}

pub fn build_test_state(doc: &crate::CompiledUiDocument, key: Option<&str>) -> MountedUiInstance {
    build_canvas_state_from_doc(
        doc,
        key,
        UICanvasBuildConfig {
            mode: crate::canvas::RenderMode::ScreenSpaceOverlay,
            scale_mode: CanvasScaleMode::ConstantPixelSize,
            target_window: PRIMARY_WINDOW_ID,
            sort_order: 0,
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

/// A fade that was over long before the clock reads zero.
pub fn finished_fade() -> transition::TransitionState {
    transition::TransitionState::new(
        transition::Segment {
            property: acacia_ui_style::longhand_id("opacity").expect("a canonical longhand"),
            start: transition::AnimatableValue::Float(0.0),
            end: transition::AnimatableValue::Float(1.0),
            duration_secs: 0.1,
            timing: acacia_ui_style::property::TimingFunction::Linear,
        },
        -1.0,
        0.0,
    )
}

pub fn changed_linked_document_replacement_reuses_key_and_requests_relative_css() {
    let original = empty_doc(vec!["old.css".to_string()]);
    let mut state = build_test_state(&original, Some("ui/menu.html"));
    state.pending_css_keys.clear();

    let changed = crate::test_support::document(
        r#"<html><head><link rel="stylesheet" href="theme.css"></head><body>changed</body></html>"#,
    );
    replace_canvas_state_document(&mut state, &changed);

    assert_eq!(state.pending_css_keys, vec!["ui/theme.css".to_string()]);
    assert_eq!(state.external_css_keys, state.pending_css_keys);
    assert_eq!(state.document_key.as_deref(), Some("ui/menu.html"));
}
