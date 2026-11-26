#[test]
fn canvas_state_layout_root_follows_dom_root() {
    let mut child = crate::DomNode::new("span");
    child.parent = Some(1);
    let mut body = crate::DomNode::new("body");
    body.children.push(0);
    let dom = DomTree {
        nodes: vec![child, body],
        root: 1,
    };
    let document = crate::tests::from_dom(dom, Vec::new());

    let state = build_canvas_state_from_doc(
        &document,
        None,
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
            depth_test: false,
            face_camera: false,
        },
    );

    let root = state
        .layout_tree
        .root()
        .expect("canvas layout tree should have a root");
    assert_eq!(document.root().index(), 1);
    assert_eq!(state.layout_tree.node_data(root).dom_index, state.root());
    assert_eq!(state.dom().node(state.root()).tag, "body");
}
