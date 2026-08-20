#[test]
fn canvas_state_layout_root_follows_dom_root() {
    let mut dom = DomTree::new();
    dom.add_node(0, "head");
    let body = dom.add_node(0, "body");
    dom.root = body;
    let document = crate::document::UIDocument {
        dom,
        stylesheets: Vec::new(),
        css_hrefs: Vec::new(),
    };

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
    assert_eq!(state.layout_tree.node_data(root).dom_index, body);
}

#[test]
fn scaled_overlay_pointer_maps_viewport_position_to_canvas_layout() {
    let state = scaled_overlay_state([1344.0, 768.0]);
    let mut sizes = HashMap::new();
    sizes.insert(PRIMARY_WINDOW_ID, (1024.0, 768.0));

    let mapped = canvas_pointer_position(&state, [512.0, 384.0], &sizes, None, None)
        .expect("pointer should map into screen-space canvas");
    let (layout_width, layout_height) = canvas_layout_size(&state, 1024.0, 768.0);

    assert!((mapped[0] - layout_width * 0.5).abs() < 0.001);
    assert!((mapped[1] - layout_height * 0.5).abs() < 0.001);
    assert!(
        (mapped[0] - 512.0).abs() > 1.0,
        "mismatched aspect ratio must not hit-test in raw viewport coordinates"
    );
}

#[test]
fn overlay_authoring_pointer_maps_preview_rect_to_target_layout() {
    let state = scaled_overlay_state([960.0, 448.0]);
    let camera = acacia_core::Entity::new(42, 0);
    let mut preview = UiScreenCameraAuthoringPreview::default();
    preview.set_main_target(camera, [120, 80, 600, 280], [1920, 896], 2.0);
    let sizes = HashMap::new();

    assert_eq!(
        canvas_viewport_size(&state, &sizes, Some(&preview), &HashMap::new()),
        Some((960.0, 448.0))
    );
    assert_eq!(
        screen_space_rect(&state, 1024.0, 768.0, 2.0, Some([120, 80, 600, 280]), None,),
        Some([120, 80, 600, 280])
    );

    let mapped = canvas_pointer_position(&state, [420.0, 220.0], &sizes, Some(&preview), None)
        .expect("pointer inside authoring rect should map");
    assert!((mapped[0] - 480.0).abs() < 0.001);
    assert!((mapped[1] - 224.0).abs() < 0.001);

    assert!(
        canvas_pointer_position(&state, [100.0, 220.0], &sizes, Some(&preview), None).is_none(),
        "pointer outside authoring rect should not hit the overlay canvas"
    );
}

#[test]
fn screen_camera_authoring_pointer_maps_preview_rect_to_target_layout() {
    let document = crate::parse_ui_document(
        r#"<style>#root { width: 100%; height: 100%; }</style><div id="root"></div>"#,
    );
    let camera = acacia_core::Entity::new(42, 0);
    let state = build_canvas_state_from_doc(
        &document,
        None,
        UICanvasBuildConfig {
            mode: crate::canvas::RenderMode::ScreenSpaceCamera,
            scale_mode: CanvasScaleMode::ScaleWithScreenSize,
            target_window: PRIMARY_WINDOW_ID,
            sort_order: 0,
            target_camera: Some(camera),
            world_placement: None,
            reference_resolution: [960.0, 448.0],
            screen_match_mode: CanvasScreenMatchMode::MatchWidthOrHeight,
            match_width_or_height: 0.5,
            pixels_per_unit: 100.0,
            world_size: [1.0, 1.0],
            depth_test: false,
            face_camera: false,
        },
    );
    let mut preview = UiScreenCameraAuthoringPreview::default();
    preview.set_main_target(camera, [120, 80, 600, 280], [1920, 896], 2.0);
    let sizes = HashMap::new();

    let mapped = canvas_pointer_position(&state, [420.0, 220.0], &sizes, Some(&preview), None)
        .expect("pointer inside authoring rect should map");
    assert!((mapped[0] - 480.0).abs() < 0.001);
    assert!((mapped[1] - 224.0).abs() < 0.001);

    assert!(
        canvas_pointer_position(&state, [100.0, 220.0], &sizes, Some(&preview), None).is_none(),
        "pointer outside authoring rect should not hit the canvas"
    );
}

#[test]
fn screen_camera_runtime_pointer_maps_camera_viewport_to_canvas_layout() {
    let document = crate::parse_ui_document(
        r#"<style>#root { width: 100%; height: 100%; }</style><div id="root"></div>"#,
    );
    let camera = acacia_core::Entity::new(42, 0);
    let state = build_canvas_state_from_doc(
        &document,
        None,
        UICanvasBuildConfig {
            mode: crate::canvas::RenderMode::ScreenSpaceCamera,
            scale_mode: CanvasScaleMode::ScaleWithScreenSize,
            target_window: PRIMARY_WINDOW_ID,
            sort_order: 0,
            target_camera: Some(camera),
            world_placement: None,
            reference_resolution: [500.0, 500.0],
            screen_match_mode: CanvasScreenMatchMode::MatchWidthOrHeight,
            match_width_or_height: 0.5,
            pixels_per_unit: 100.0,
            world_size: [1.0, 1.0],
            depth_test: false,
            face_camera: false,
        },
    );
    let mut sizes = HashMap::new();
    sizes.insert(PRIMARY_WINDOW_ID, (1000.0, 500.0));

    let mapped = canvas_pointer_position(
        &state,
        [500.0, 250.0],
        &sizes,
        None,
        Some([0.25, 0.0, 0.5, 1.0]),
    )
    .expect("pointer inside runtime camera viewport maps");
    assert!((mapped[0] - 250.0).abs() < 0.001);
    assert!((mapped[1] - 250.0).abs() < 0.001);

    assert!(
        canvas_pointer_position(
            &state,
            [100.0, 250.0],
            &sizes,
            None,
            Some([0.25, 0.0, 0.5, 1.0]),
        )
        .is_none(),
        "pointer outside runtime camera viewport should not hit the canvas"
    );
}

#[test]
fn text_align_offsets_lines_inside_layout_width() {
    assert_eq!(line_text_offset_x(TextAlign::Left, 100.0, 40.0), 0.0);
    assert_eq!(line_text_offset_x(TextAlign::Center, 100.0, 40.0), 30.0);
    assert_eq!(line_text_offset_x(TextAlign::Right, 100.0, 40.0), 60.0);
}

#[test]
fn sprite_image_uvs_rewrite_matching_image_batches() {
    let mut draw_list = UiDrawList::new();
    draw_list.image_instances = vec![
        UiTextInstance {
            position: [0.0, 0.0],
            size: [16.0, 16.0],
            uv_min: [0.0, 0.0],
            uv_max: [1.0, 1.0],
            color: [1.0, 1.0, 1.0, 1.0],
        },
        UiTextInstance {
            position: [16.0, 0.0],
            size: [16.0, 16.0],
            uv_min: [0.0, 0.0],
            uv_max: [1.0, 1.0],
            color: [1.0, 1.0, 1.0, 1.0],
        },
        UiTextInstance {
            position: [32.0, 0.0],
            size: [16.0, 16.0],
            uv_min: [0.0, 0.0],
            uv_max: [1.0, 1.0],
            color: [1.0, 1.0, 1.0, 1.0],
        },
    ];
    draw_list.batches = vec![
        UiBatch {
            kind: BatchKind::Image,
            instance_start: 0,
            instance_count: 2,
            scissor: None,
            image_key: Some("hero".to_string()),
        },
        UiBatch {
            kind: BatchKind::Image,
            instance_start: 2,
            instance_count: 1,
            scissor: None,
            image_key: Some("background".to_string()),
        },
    ];

    let mut sprite_uvs = HashMap::new();
    sprite_uvs.insert(
        "hero".to_string(),
        ResolvedUiImage {
            uv_min: [0.25, 0.5],
            uv_max: [0.5, 0.75],
            size_px: [64.0, 64.0],
        },
    );

    let mut instances = Vec::new();
    resolved_ui_image_instances_into(&draw_list, &sprite_uvs, &mut instances);
    assert_eq!(instances[0].uv_min, [0.25, 0.5]);
    assert_eq!(instances[0].uv_max, [0.5, 0.75]);
    assert_eq!(instances[1].uv_min, [0.25, 0.5]);
    assert_eq!(instances[1].uv_max, [0.5, 0.75]);
    assert_eq!(instances[2].uv_min, [0.0, 0.0]);
    assert_eq!(instances[2].uv_max, [1.0, 1.0]);
}

#[test]
fn ui_image_keys_reuses_seen_scratch() {
    let mut draw_list = UiDrawList::new();
    draw_list.batches = vec![
        UiBatch {
            kind: BatchKind::Image,
            instance_start: 0,
            instance_count: 1,
            scissor: None,
            image_key: Some("hero".to_string()),
        },
        UiBatch {
            kind: BatchKind::Image,
            instance_start: 1,
            instance_count: 1,
            scissor: None,
            image_key: Some("hero".to_string()),
        },
        UiBatch {
            kind: BatchKind::Image,
            instance_start: 2,
            instance_count: 0,
            scissor: None,
            image_key: Some("ignored".to_string()),
        },
        UiBatch {
            kind: BatchKind::Rect,
            instance_start: 0,
            instance_count: 1,
            scissor: None,
            image_key: Some("not-image".to_string()),
        },
        UiBatch {
            kind: BatchKind::Image,
            instance_start: 3,
            instance_count: 1,
            scissor: None,
            image_key: Some("background".to_string()),
        },
    ];
    let mut keys = Vec::new();
    let mut seen = HashSet::new();

    ui_image_keys_into(&draw_list, &mut keys, &mut seen);
    let seen_capacity = seen.capacity();
    assert_eq!(keys, vec!["hero".to_string(), "background".to_string()]);
    assert!(seen_capacity >= 2);
    assert!(seen.is_empty());

    keys.clear();
    ui_image_keys_into(&draw_list, &mut keys, &mut seen);
    assert_eq!(keys, vec!["hero".to_string(), "background".to_string()]);
    assert_eq!(seen.capacity(), seen_capacity);
    assert!(seen.is_empty());
}

// -----------------------------------------------------------------------
// External stylesheet loading
// -----------------------------------------------------------------------

fn empty_doc(css_hrefs: Vec<String>) -> crate::document::UIDocument {
    crate::document::UIDocument {
        dom: DomTree::new(),
        stylesheets: Vec::new(),
        css_hrefs,
    }
}

fn build_test_state(doc: &crate::document::UIDocument, key: Option<&str>) -> UICanvasState {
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
        },
    )
}

#[test]
fn transition_system_reuses_empty_node_scratch() {
    let mut world = World::new();
    let entity = world.spawn();
    let doc = empty_doc(Vec::new());
    let mut state = build_test_state(&doc, None);
    state.transitions.insert(
        0,
        vec![transition::TransitionState {
            property: "opacity".to_string(),
            start_value: transition::AnimatableValue::Float(0.0),
            end_value: transition::AnimatableValue::Float(1.0),
            start_time_secs: -1.0,
            duration_secs: 0.1,
            timing_function: acacia_ui_style::property::TimingFunction::Linear,
        }],
    );
    state.transitions.insert(
        99,
        vec![transition::TransitionState {
            property: "opacity".to_string(),
            start_value: transition::AnimatableValue::Float(0.0),
            end_value: transition::AnimatableValue::Float(1.0),
            start_time_secs: -1.0,
            duration_secs: 0.1,
            timing_function: acacia_ui_style::property::TimingFunction::Linear,
        }],
    );
    let mut store = UiDocumentStore::new();
    store.insert(entity, state);
    world.insert_resource(store);
    world.insert_resource(UiTransitionScratch {
        empty_nodes: Vec::with_capacity(8),
    });
    let original_capacity = world
        .get_resource::<UiTransitionScratch>()
        .unwrap()
        .empty_nodes
        .capacity();

    ui_transition_system(&mut world);

    let scratch = world.get_resource::<UiTransitionScratch>().unwrap();
    assert!(scratch.empty_nodes.is_empty());
    assert_eq!(scratch.empty_nodes.capacity(), original_capacity);
    let store = world.get_resource::<UiDocumentStore>().unwrap();
    let state = store.get(entity).unwrap();
    assert!(state.transitions.is_empty());
    assert!(state.dom.nodes[0].dirty.intersects(DirtyFlags::PAINT_DIRTY));
}

#[test]
fn resolve_css_href_joins_relative_to_document_dir() {
    assert_eq!(
        resolve_css_href("ui/menu.html", "theme.css"),
        "ui/theme.css"
    );
    assert_eq!(
        resolve_css_href("ui/menu.html", "styles/theme.css"),
        "ui/styles/theme.css"
    );
    assert_eq!(resolve_css_href("menu.html", "theme.css"), "theme.css");
}

#[test]
fn resolve_css_href_passes_absolute_hrefs_through() {
    assert_eq!(
        resolve_css_href("ui/menu.html", "assets://theme.css"),
        "assets://theme.css"
    );
    assert_eq!(resolve_css_href("ui/menu.html", "/theme.css"), "theme.css");
}

#[test]
fn build_canvas_state_dedups_css_hrefs() {
    let doc = empty_doc(vec![
        "theme.css".to_string(),
        "theme.css".to_string(),
        "other.css".to_string(),
    ]);
    let state = build_test_state(&doc, Some("ui/menu.html"));
    assert_eq!(
        state.pending_css_keys,
        vec!["ui/theme.css".to_string(), "ui/other.css".to_string()],
        "duplicate hrefs should resolve to a single pending key"
    );
}

#[test]
fn build_canvas_state_drops_css_hrefs_without_document_key() {
    let doc = empty_doc(vec!["theme.css".to_string()]);
    let state = build_test_state(&doc, None);
    assert!(
        state.pending_css_keys.is_empty(),
        "unresolvable document key should drop external stylesheet hrefs"
    );
}

#[test]
fn identical_linked_document_replacement_preserves_loaded_state_and_cache() {
    let doc = empty_doc(vec!["theme.css".to_string()]);
    let mut state = build_test_state(&doc, Some("ui/menu.html"));
    state.pending_css_keys.clear();
    state.geometry_cache.insert(0, NodeGeometry::default());

    replace_canvas_state_document(&mut state, &doc);

    assert!(state.geometry_cache.get(0).is_some());
    assert!(state.pending_css_keys.is_empty());
    assert_eq!(state.external_css_keys, vec!["ui/theme.css".to_string()]);
    assert_eq!(state.document_key.as_deref(), Some("ui/menu.html"));
}

#[test]
fn changed_linked_document_replacement_reuses_key_and_requests_relative_css() {
    let original = empty_doc(vec!["old.css".to_string()]);
    let mut state = build_test_state(&original, Some("ui/menu.html"));
    state.pending_css_keys.clear();

    let mut changed = empty_doc(vec!["theme.css".to_string()]);
    changed.dom.nodes[changed.dom.root as usize].text_content = Some("changed".to_string());
    replace_canvas_state_document(&mut state, &changed);

    assert_eq!(state.pending_css_keys, vec!["ui/theme.css".to_string()]);
    assert_eq!(state.external_css_keys, state.pending_css_keys);
    assert_eq!(state.document_key.as_deref(), Some("ui/menu.html"));
}

#[test]
fn authored_css_display_rules_resolve_for_preview_state() {
    let doc = crate::parse_ui_document(
        r#"
            <html>
              <head>
                <style>
                  #play-button { display: flex; }
                  #load-button { display: none; }
                </style>
              </head>
              <body>
                <div id="play-button">PLAY</div>
                <div id="load-button">LOAD</div>
              </body>
            </html>
            "#,
    );
    let mut state = build_test_state(&doc, None);

    resolve_styles_for_canvas(&mut state, 0.0);

    let play = state
        .dom
        .query_selector("#play-button")
        .expect("play button");
    let load = state
        .dom
        .query_selector("#load-button")
        .expect("load button");
    assert_eq!(state.dom.node(play).computed_style.display, Display::Flex);
    assert_eq!(state.dom.node(load).computed_style.display, Display::None);
}

#[test]
fn runtime_style_transition_repaints_nested_absolute_panel() {
    let doc = crate::parse_ui_document(
        r##"
            <html>
              <head>
                <style>
                  html, body, #title-screen, #game-screen, #howto { display: flex; }
                  html, body {
                    width: 100%;
                    height: 100%;
                    margin: 0;
                    padding: 0;
                  }
                  body {
                    flex-direction: column;
                  }
                  #title-screen {
                    width: 100%;
                    height: 100%;
                    position: relative;
                    left: 0px;
                    top: 0px;
                    background-color: #ff0000;
                  }
                  #game-screen {
                    width: 100%;
                    height: 100%;
                    position: absolute;
                    left: -2000px;
                    top: 0px;
                    flex-direction: column;
                  }
                  #howto {
                    width: 100px;
                    height: 50px;
                    position: absolute;
                    left: -2000px;
                    top: 10px;
                    background-color: transparent;
                    background-image: url("project://assets/ui/chrome/instructions.png");
                    color: #373737;
                  }
                </style>
              </head>
              <body>
                <div id="title-screen"></div>
                <div id="game-screen">
                  <div id="howto">How to play</div>
                </div>
              </body>
            </html>
            "##,
    );
    let mut state = build_canvas_state_from_doc(
        &doc,
        None,
        UICanvasBuildConfig {
            mode: crate::canvas::RenderMode::ScreenSpaceOverlay,
            scale_mode: CanvasScaleMode::ScaleWithScreenSize,
            target_window: PRIMARY_WINDOW_ID,
            sort_order: 0,
            target_camera: None,
            world_placement: None,
            reference_resolution: [1344.0, 768.0],
            screen_match_mode: CanvasScreenMatchMode::MatchWidthOrHeight,
            match_width_or_height: 0.5,
            pixels_per_unit: 100.0,
            world_size: [1.0, 1.0],
            depth_test: true,
            face_camera: false,
        },
    );
    resolve_styles_for_canvas(&mut state, 0.0);
    let title = state
        .dom
        .query_selector("#title-screen")
        .expect("title screen");
    let game = state
        .dom
        .query_selector("#game-screen")
        .expect("game screen");
    let howto = state.dom.query_selector("#howto").expect("howto");

    set_inline_style_property(&mut state, title, "left", "-2000px");
    set_inline_style_property(&mut state, title, "opacity", "0");
    set_inline_style_property(&mut state, game, "left", "0px");
    set_inline_style_property(&mut state, howto, "left", "253px");
    set_inline_style_property(&mut state, howto, "top", "160px");

    let mut world = World::new();
    world.insert_resource(WindowState {
        width: 2560,
        height: 1440,
        scale_factor: 2.0,
        ..WindowState::default()
    });
    world.insert_resource(UiFrameContext::default());
    world.insert_resource(UiDocumentStore::new());
    world.insert_resource(FontSystem::new());
    world.insert_resource(GlyphAtlas::new());
    world.insert_resource(UiDrawList::new());
    world.insert_resource(UiOverlayDrawList::new());
    world.insert_resource(UiScreenCameraDrawList::new());
    world.insert_resource(UiWorldSpaceDrawList::new());
    let entity = world.spawn();
    world
        .resource_mut::<UiDocumentStore>()
        .insert(entity, state);

    ui_frame_context_system(&mut world);
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    ui_text_shaping_system(&mut world);
    ui_paint_system(&mut world);

    let draw_list = world.resource::<UiDrawList>();
    assert!(
            draw_list.image_instances.iter().any(|image| {
                image.position == [253.0, 160.0]
                    && image.size == [100.0, 50.0]
                    && image.color[3] > 0.9
            }),
            "runtime style writes should repaint visible nested image-backed how-to panel, images: {:?}",
            draw_list.image_instances
        );
    assert!(
        draw_list
            .text_instances
            .iter()
            .any(|text| text.position[0] >= 253.0 && text.position[1] >= 160.0),
        "runtime style writes should repaint nested how-to text, text: {:?}",
        draw_list.text_instances
    );
}
