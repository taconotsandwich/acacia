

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
    crate::test_support::systems::changed_linked_document_replacement_reuses_key_and_requests_relative_css();
}

#[test]
fn authored_css_display_rules_resolve_for_preview_state() {
    let doc = crate::test_support::document(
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
