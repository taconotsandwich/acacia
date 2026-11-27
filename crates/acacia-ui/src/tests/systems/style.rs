fn empty_doc(css_hrefs: Vec<String>) -> crate::CompiledUiDocument {
    let links = css_hrefs
        .into_iter()
        .map(|href| format!(r#"<link rel="stylesheet" href="{href}">"#))
        .collect::<String>();
    crate::tests::document(&format!("<html><head>{links}</head><body></body></html>"))
}

fn build_test_state(doc: &crate::CompiledUiDocument, key: Option<&str>) -> MountedUiInstance {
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

/// A fade that was over long before the clock reads zero.
fn finished_fade() -> transition::TransitionState {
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

#[test]
fn transition_system_reuses_empty_node_scratch() {
    let mut world = World::new();
    let entity = world.spawn();
    let doc = empty_doc(Vec::new());
    let mut state = build_test_state(&doc, None);
    state.transitions.insert(0, vec![finished_fade()]);
    state.transitions.insert(99, vec![finished_fade()]);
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
    assert!(state.nodes[0].dirty.intersects(DirtyFlags::PAINT_DIRTY));
}

#[test]
fn resolve_css_href_joins_relative_to_document_dir() {
    assert_eq!(
        resolve_css_href("ui/menu.html", "theme.css"),
        Some("ui/theme.css".into())
    );
    assert_eq!(
        resolve_css_href("ui/menu.html", "styles/theme.css"),
        Some("ui/styles/theme.css".into())
    );
    assert_eq!(
        resolve_css_href("menu.html", "theme.css"),
        Some("theme.css".into())
    );
    assert_eq!(
        resolve_css_href("project://assets/ui/windows/main.html", "../theme.css"),
        Some("project://assets/ui/theme.css".into())
    );
    assert_eq!(
        resolve_css_href("package://editor/ui/main.html", "../theme.css"),
        Some("package://editor/theme.css".into())
    );
    assert_eq!(
        resolve_css_href("project://assets/ui/main.html", "../../outside.css"),
        None
    );
    assert_eq!(
        resolve_css_href("package://editor/ui/main.html", "../../outside.css"),
        None
    );
}

#[test]
fn resolve_css_href_passes_absolute_hrefs_through() {
    assert_eq!(
        resolve_css_href("ui/menu.html", "assets://theme.css"),
        Some("assets://theme.css".into())
    );
    assert_eq!(
        resolve_css_href("ui/menu.html", "/theme.css"),
        Some("theme.css".into())
    );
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
pub(super) fn changed_linked_document_replacement_reuses_key_and_requests_relative_css() {
    let original = empty_doc(vec!["old.css".to_string()]);
    let mut state = build_test_state(&original, Some("ui/menu.html"));
    state.pending_css_keys.clear();

    let changed = crate::tests::document(
        r#"<html><head><link rel="stylesheet" href="theme.css"></head><body>changed</body></html>"#,
    );
    replace_canvas_state_document(&mut state, &changed);

    assert_eq!(state.pending_css_keys, vec!["ui/theme.css".to_string()]);
    assert_eq!(state.external_css_keys, state.pending_css_keys);
    assert_eq!(state.document_key.as_deref(), Some("ui/menu.html"));
}

#[test]
fn authored_css_display_rules_resolve_for_preview_state() {
    let doc = crate::tests::document(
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

    resolve_styles_for_canvas(&mut state, MediaEnvironment::default(), 0.0);

    let play = state
        .dom()
        .query_selector("#play-button")
        .expect("play button");
    let load = state
        .dom()
        .query_selector("#load-button")
        .expect("load button");
    assert_eq!(
        state.nodes[play as usize].computed_style.display,
        Display::Flex
    );
    assert_eq!(
        state.nodes[load as usize].computed_style.display,
        Display::None
    );
}
