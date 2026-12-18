use super::*;
#[test]
fn insert_element_before_sibling_matches_indentation() {
    let fragment = r#"<button acacia-id="pause" class="primary">Pause</button>"#;
    let edited = insert_element(None, SMALL, "quit", InsertPosition::Before, fragment).unwrap();
    assert!(edited.contains(concat!(
        "      <button acacia-id=\"pause\" class=\"primary\">Pause</button>\n",
        "      <button acacia-id=\"quit\">Quit</button>",
    )));
    check(None, &edited).unwrap();
}

#[test]
fn insert_element_before_inline_target_stays_in_parent_and_order() {
    let markup = concat!(
        r#"<!DOCTYPE html><html><body><div acacia-id="parent">"#,
        r#"<label acacia-id="first">First</label>"#,
        r#"<button acacia-id="target">Target</button></div></body></html>"#,
    );
    let fragment = r#"<label acacia-id="inserted">Inserted</label>"#;
    let edited = insert_element(None, markup, "target", InsertPosition::Before, fragment).unwrap();

    assert_eq!(
        edited,
        concat!(
            r#"<!DOCTYPE html><html><body><div acacia-id="parent">"#,
            r#"<label acacia-id="first">First</label>"#,
            r#"<label acacia-id="inserted">Inserted</label>"#,
            r#"<button acacia-id="target">Target</button></div></body></html>"#,
        ),
    );
    assert_eq!(child_ids(&edited, "parent"), vec!["first", "inserted", "target"]);
}

#[test]
fn insert_element_after_sibling_matches_indentation() {
    let fragment = r#"<button acacia-id="pause">Pause</button>"#;
    let edited = insert_element(None, SMALL, "start", InsertPosition::After, fragment).unwrap();
    assert!(edited.contains(concat!(
        "      <button acacia-id=\"start\" class=\"primary\">Start</button>\n",
        "      <button acacia-id=\"pause\">Pause</button>",
    )));
    check(None, &edited).unwrap();
}

#[test]
fn insert_element_into_parent_appends_child() {
    let fragment = r#"<label acacia-id="footer">Footer</label>"#;
    let edited = insert_element(None, SMALL, "panel", InsertPosition::Into, fragment).unwrap();
    assert!(edited.contains(
        "      <button acacia-id=\"quit\">Quit</button>\n      <label acacia-id=\"footer\">Footer</label>\n    </div>"
    ));
    check(None, &edited).unwrap();
}

#[test]
fn insert_element_into_empty_element_breaks_it_open() {
    let markup = r#"<!DOCTYPE html><html><body>
    <div acacia-id="p"></div>
  </body></html>"#;
    let fragment = r#"<label acacia-id="child">Child</label>"#;
    let edited = insert_element(None, markup, "p", InsertPosition::Into, fragment).unwrap();
    assert!(document_ids(&edited).iter().any(|i| i == "child"));
    check(None, &edited).unwrap();
}

#[test]
fn insert_element_reindents_multiline_fragment() {
    // The fragment carries its own two-space nesting; the splice preserves that
    // relative structure while shifting the whole block to the child indent.
    let fragment = "<div acacia-id=\"group\">\n  <label acacia-id=\"inner\">Inner</label>\n</div>";
    let edited = insert_element(None, SMALL, "panel", InsertPosition::Into, fragment).unwrap();
    assert!(edited.contains(
        "      <div acacia-id=\"group\">\n        <label acacia-id=\"inner\">Inner</label>\n      </div>\n    </div>"
    ));
    check(None, &edited).unwrap();
}

#[test]
fn insert_into_body_appends_top_level_element() {
    let fragment = r#"<div acacia-id="footer"></div>"#;
    let edited = insert_into_body(None, SMALL, fragment).unwrap();
    // The new panel lands as the body's last child at the body-child indent, and
    // the prolog + inline style survive byte-for-byte.
    assert!(edited.contains("    </div>\n    <div acacia-id=\"footer\"></div>\n  </body>"));
    assert!(edited.starts_with("<!doctype html>\n<!-- small hud fixture -->\n"));
    assert!(edited.contains("#panel { padding: 8px; }"));
    check(None, &edited).unwrap();
}

#[test]
fn insert_into_empty_body_breaks_it_open() {
    let markup = r#"<!DOCTYPE html><html><body></body></html>"#;
    let fragment = r#"<div acacia-id="root"></div>"#;
    let edited = insert_into_body(None, markup, fragment).unwrap();
    let ids = document_ids(&edited);
    assert!(ids.iter().any(|i| i == "root"));
    check(None, &edited).unwrap();
}

// --- delete_element ------------------------------------------------------

#[test]
fn delete_element_removes_its_own_line() {
    let edited = delete_element(None, SMALL, "start").unwrap();
    assert!(!edited.contains("acacia-id=\"start\""));
    // The neighbouring lines close up with no blank line left behind.
    assert!(edited.contains(concat!(
        "      <label acacia-id=\"title\" class=\"primary\">Title</label>\n",
        "      <button acacia-id=\"quit\">Quit</button>",
    )));
    check(None, &edited).unwrap();
}

#[test]
fn delete_element_leaves_the_rest_byte_identical() {
    let edited = delete_element(None, SMALL, "quit").unwrap();
    // Everything before the deleted line is unchanged; only the quit line and
    // its newline are gone.
    let deleted_line = "      <button acacia-id=\"quit\">Quit</button>\n";
    assert_eq!(SMALL.replace(deleted_line, ""), edited);
}

// --- move_element --------------------------------------------------------
