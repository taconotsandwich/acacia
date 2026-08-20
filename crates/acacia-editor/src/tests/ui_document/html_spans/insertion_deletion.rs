use super::*;

#[test]
fn insert_element_before_sibling_matches_indentation() {
    let fragment = r#"<button data-acacia-id="pause" class="primary">Pause</button>"#;
    let edited = insert_element(SMALL, "quit", InsertPosition::Before, fragment).unwrap();
    assert!(edited.contains(
        "      <button data-acacia-id=\"pause\" class=\"primary\">Pause</button>\n      <button data-acacia-id=\"quit\">Quit</button>"
    ));
    parse_ui_document(&edited).unwrap();
}

#[test]
fn insert_element_before_inline_target_stays_in_parent_and_order() {
    let markup = r#"<html><body><panel data-acacia-id="parent"><label data-acacia-id="first">First</label><button data-acacia-id="target">Target</button></panel></body></html>"#;
    let fragment = r#"<label data-acacia-id="inserted">Inserted</label>"#;
    let edited = insert_element(markup, "target", InsertPosition::Before, fragment).unwrap();

    assert_eq!(
        edited,
        r#"<html><body><panel data-acacia-id="parent"><label data-acacia-id="first">First</label><label data-acacia-id="inserted">Inserted</label><button data-acacia-id="target">Target</button></panel></body></html>"#
    );
    let root = parse_ui_document(&edited).unwrap();
    let parent = find_child(&root, "parent").expect("parent panel");
    assert_eq!(
        parent
            .children
            .iter()
            .map(|child| child.id.as_str())
            .collect::<Vec<_>>(),
        vec!["first", "inserted", "target"]
    );
}

#[test]
fn insert_element_after_sibling_matches_indentation() {
    let fragment = r#"<button data-acacia-id="pause">Pause</button>"#;
    let edited = insert_element(SMALL, "start", InsertPosition::After, fragment).unwrap();
    assert!(edited.contains(
        "      <button data-acacia-id=\"start\" class=\"primary\">Start</button>\n      <button data-acacia-id=\"pause\">Pause</button>"
    ));
    parse_ui_document(&edited).unwrap();
}

#[test]
fn insert_element_into_parent_appends_child() {
    let fragment = r#"<label data-acacia-id="footer">Footer</label>"#;
    let edited = insert_element(SMALL, "panel", InsertPosition::Into, fragment).unwrap();
    assert!(edited.contains(
        "      <button data-acacia-id=\"quit\">Quit</button>\n      <label data-acacia-id=\"footer\">Footer</label>\n    </panel>"
    ));
    parse_ui_document(&edited).unwrap();
}

#[test]
fn insert_element_into_empty_element_breaks_it_open() {
    let markup = r#"<html><body>
    <panel data-acacia-id="p"></panel>
  </body></html>"#;
    let fragment = r#"<label data-acacia-id="child">Child</label>"#;
    let edited = insert_element(markup, "p", InsertPosition::Into, fragment).unwrap();
    let root = parse_ui_document(&edited).unwrap();
    let ids = {
        let mut ids = Vec::new();
        collect_ids(&root, &mut ids);
        ids
    };
    assert!(ids.contains(&"child".to_string()));
}

#[test]
fn insert_element_reindents_multiline_fragment() {
    // The fragment carries its own two-space nesting; the splice preserves that
    // relative structure while shifting the whole block to the child indent.
    let fragment = "<panel data-acacia-id=\"group\">\n  <label data-acacia-id=\"inner\">Inner</label>\n</panel>";
    let edited = insert_element(SMALL, "panel", InsertPosition::Into, fragment).unwrap();
    assert!(edited.contains(
        "      <panel data-acacia-id=\"group\">\n        <label data-acacia-id=\"inner\">Inner</label>\n      </panel>\n    </panel>"
    ));
    parse_ui_document(&edited).unwrap();
}

#[test]
fn insert_into_body_appends_top_level_element() {
    let fragment = r#"<panel data-acacia-id="footer"></panel>"#;
    let edited = insert_into_body(SMALL, fragment).unwrap();
    // The new panel lands as the body's last child at the body-child indent, and
    // the prolog + inline style survive byte-for-byte.
    assert!(
        edited.contains("    </panel>\n    <panel data-acacia-id=\"footer\"></panel>\n  </body>")
    );
    assert!(edited.starts_with("<!doctype html>\n<!-- small hud fixture -->\n"));
    assert!(edited.contains("#panel { padding: 8px; }"));
    parse_ui_document(&edited).unwrap();
}

#[test]
fn insert_into_empty_body_breaks_it_open() {
    let markup = r#"<html><body></body></html>"#;
    let fragment = r#"<panel data-acacia-id="root"></panel>"#;
    let edited = insert_into_body(markup, fragment).unwrap();
    let ids = document_ids(&edited);
    assert!(ids.contains(&"root".to_string()));
    parse_ui_document(&edited).unwrap();
}

// --- delete_element ------------------------------------------------------

#[test]
fn delete_element_removes_its_own_line() {
    let edited = delete_element(SMALL, "start").unwrap();
    assert!(!edited.contains("data-acacia-id=\"start\""));
    // The neighbouring lines close up with no blank line left behind.
    assert!(edited.contains(
        "      <label data-acacia-id=\"title\" class=\"primary\">Title</label>\n      <button data-acacia-id=\"quit\">Quit</button>"
    ));
    parse_ui_document(&edited).unwrap();
}

#[test]
fn delete_element_leaves_the_rest_byte_identical() {
    let edited = delete_element(SMALL, "quit").unwrap();
    // Everything before the deleted line is unchanged; only the quit line and
    // its newline are gone.
    let deleted_line = "      <button data-acacia-id=\"quit\">Quit</button>\n";
    assert_eq!(SMALL.replace(deleted_line, ""), edited);
}

// --- move_element --------------------------------------------------------
