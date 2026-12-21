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
    assert_eq!(
        resolve_css_href("ui/menu.html", "asset:00000000-0000-0000-0000-000000000001"),
        Some("asset:00000000-0000-0000-0000-000000000001".into())
    );
}

#[test]
fn build_canvas_state_dedups_css_hrefs() {
    let doc = empty_doc(vec![
        "theme.css".to_string(),
        "theme.css".to_string(),
        "other.css".to_string(),
    ]);
    let (_, state) = build_test_state(&doc, Some("ui/menu.html"));
    assert_eq!(
        state.pending_css_keys,
        vec!["ui/theme.css".to_string(), "ui/other.css".to_string()],
        "duplicate hrefs should resolve to a single pending key"
    );
    assert_eq!(
        state.stylesheet_link_slots,
        [Some(0), Some(0), Some(1)],
        "each link still names the slot of its sheet"
    );
}

#[test]
fn build_canvas_state_leaves_a_link_that_escapes_its_root_without_a_slot() {
    let doc = empty_doc(vec!["../../outside.css".to_string(), "theme.css".to_string()]);
    let (_, state) = build_test_state(&doc, Some("project://assets/ui/main.html"));
    assert_eq!(state.external_css_keys, ["project://assets/ui/theme.css"]);
    assert_eq!(state.stylesheet_link_slots, [None, Some(0)]);
}

#[test]
fn build_canvas_state_drops_css_hrefs_without_document_key() {
    let doc = empty_doc(vec!["theme.css".to_string()]);
    let (_, state) = build_test_state(&doc, None);
    assert!(
        state.pending_css_keys.is_empty(),
        "unresolvable document key should drop external stylesheet hrefs"
    );
    assert_eq!(state.stylesheet_link_slots, [None]);
}

#[test]
fn identical_linked_document_replacement_preserves_loaded_state_and_cache() {
    let doc = empty_doc(vec!["theme.css".to_string()]);
    let (mut world, mut state) = build_test_state(&doc, Some("ui/menu.html"));
    let root = state.root();
    state.pending_css_keys.clear();
    state.geometry_cache.insert(root, NodeGeometry::default());

    let _ = replace_canvas_state_document(&mut world, &mut state, &doc);

    assert!(state.geometry_cache.get(root).is_some());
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
    let (mut world, mut state) = build_test_state(&doc, None);

    resolve_styles_for_canvas(&mut world, &mut state, MediaEnvironment::default(), 0.0);

    let play = state
        .query_selector(&world, "#play-button")
        .expect("play button");
    let load = state
        .query_selector(&world, "#load-button")
        .expect("load button");
    assert_eq!(state.style(&world, play).display, Display::Flex);
    assert_eq!(state.style(&world, load).display, Display::None);
}
