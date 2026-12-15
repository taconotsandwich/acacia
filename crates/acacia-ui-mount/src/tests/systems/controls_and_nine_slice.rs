/// A remount is a new set of elements: the runtime state of the mount it
/// replaces is not carried onto them. (A reload whose content is identical is
/// not a remount at all -- it keeps the mount, and everything on it.)
#[test]
fn native_control_state_resets_on_document_reload() {
    let doc = crate::test_support::document(TOGGLE_DOC);
    let mut state = build_canvas_state_from_doc(
        &doc,
        None,
        UICanvasBuildConfig {
            mode: crate::canvas::RenderMode::ScreenSpaceOverlay,
            scale_mode: CanvasScaleMode::ConstantPixelSize,
            target_window: PRIMARY_WINDOW_ID,
            sort_layer: 1,
            sort_order: 0,
            target_camera: None,
            world_placement: None,
            reference_resolution: [200.0, 200.0],
            screen_match_mode: CanvasScreenMatchMode::MatchWidthOrHeight,
            match_width_or_height: 0.5,
            pixels_per_unit: 100.0,
            world_size: [1.0, 1.0],
            depth_test: true,
            face_camera: false,
            clock: acacia_core::ClockId::REAL,
        },
    );

    // Simulate runtime interaction: the toggle is checked, an input focused.
    let t = state.dom().query_selector("#t").unwrap();
    state.live_node_mut(t).unwrap().set_value("checked", "true");
    state.focused_node = Some(t);
    state.live_node_mut(t).unwrap().text_field_mut().apply(
        "abc",
        acacia_ui_text::TextFieldPolicy::default(),
        acacia_ui_text::TextFieldOp::SelectAll,
    );

    // Reloading from a document whose content differs remounts the canvas, and
    // the new mount starts from what the author wrote.
    let reloaded =
        crate::test_support::document(&TOGGLE_DOC.replace("</body>", "<div id=\"added\"></div></body>"));
    let _ = replace_canvas_state_document(&mut state, &reloaded);
    let t = state.dom().query_selector("#t").unwrap();
    assert!(
        !state.is_checked(t),
        "reload should reset runtime checked state to authored"
    );
    assert_eq!(state.focused_node, None, "reload should clear focus");
    assert_eq!(
        state.selection().caret(),
        0,
        "reload should reset the caret"
    );
}

// -----------------------------------------------------------------------
// Nine-slice (`border-image`) destination geometry
// -----------------------------------------------------------------------
