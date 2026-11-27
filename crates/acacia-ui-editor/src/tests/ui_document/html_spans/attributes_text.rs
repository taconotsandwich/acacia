use super::*;

#[test]
fn set_attribute_replaces_double_quoted_value() {
    let edited = set_attribute(None, SMALL, "start", "class", "danger").unwrap();
    let (before, after) = diff_region(SMALL, &edited);
    assert_eq!(before, "primary");
    assert_eq!(after, "danger");
    assert!(edited.contains("class=\"danger\""));
}

#[test]
fn set_attribute_replaces_single_quoted_value_preserving_quotes() {
    let markup =
        r#"<html><body><label data-acacia-id="l" class='primary'>Hi</label></body></html>"#;
    let edited = set_attribute(None, markup, "l", "class", "danger").unwrap();
    assert!(edited.contains("class='danger'"));
    let (before, after) = diff_region(markup, &edited);
    assert_eq!(before, "primary");
    assert_eq!(after, "danger");
}

#[test]
fn set_attribute_inserts_missing_attribute_before_close() {
    let edited = set_attribute(None, SMALL, "quit", "accessibility-description", "Leave").unwrap();
    let (before, after) = diff_region(SMALL, &edited);
    assert_eq!(before, "");
    assert_eq!(after, " accessibility-description=\"Leave\"");
    assert!(edited.contains(
        "<button data-acacia-id=\"quit\" accessibility-description=\"Leave\">Quit</button>"
    ));
}

#[test]
fn set_attribute_escapes_special_characters() {
    let edited = set_attribute(
        None,
        SMALL,
        "quit",
        "accessibility-description",
        "a & b < c \"d\"",
    )
    .unwrap();
    assert!(edited.contains("accessibility-description=\"a &amp; b &lt; c &quot;d&quot;\""));
    // Escaped output still parses.
    check(None, &edited).unwrap();
}

#[test]
fn set_attribute_accepts_multibyte_value() {
    let edited = set_attribute(
        None,
        SMALL,
        "title",
        "accessibility-label",
        "Café ☕ 日本語",
    )
    .unwrap();
    assert!(edited.contains("accessibility-label=\"Café ☕ 日本語\""));
    check(None, &edited).unwrap();
    let (before, after) = diff_region(SMALL, &edited);
    assert_eq!(before, "");
    assert_eq!(after, " accessibility-label=\"Café ☕ 日本語\"");
}

#[test]
fn set_attribute_rejects_invalid_name() {
    let err = set_attribute(None, SMALL, "quit", "aria label", "x").unwrap_err();
    assert!(matches!(err, HtmlSpanError::InvalidAttributeName(_)));
}

// --- remove_attribute ----------------------------------------------------

#[test]
fn remove_attribute_drops_attribute_and_leading_space() {
    let edited = set_attribute(None, SMALL, "quit", "accessibility-description", "Leave").unwrap();
    let restored = remove_attribute(None, &edited, "quit", "accessibility-description").unwrap();
    assert_eq!(restored, SMALL);
}

#[test]
fn remove_attribute_absent_is_noop() {
    let restored = remove_attribute(None, SMALL, "quit", "accessibility-description").unwrap();
    assert_eq!(restored, SMALL);
}

// --- set_text ------------------------------------------------------------

#[test]
fn set_text_replaces_leaf_text() {
    let edited = set_text(None, SMALL, "title", "Renamed").unwrap();
    let (before, after) = diff_region(SMALL, &edited);
    assert_eq!(before, "Title");
    assert_eq!(after, "Renamed");
}

#[test]
fn set_text_escapes_and_supports_multibyte() {
    let edited = set_text(None, SMALL, "title", "1 < 2 & café ☕").unwrap();
    let (before, after) = diff_region(SMALL, &edited);
    assert_eq!(before, "Title");
    assert_eq!(after, "1 &lt; 2 &amp; café ☕");
    check(None, &edited).unwrap();
}

#[test]
fn set_text_rejects_elements_with_children() {
    let err = set_text(None, SMALL, "panel", "nope").unwrap_err();
    assert!(matches!(err, HtmlSpanError::TextWithChildren(_)));
}

// --- nested same-tag -----------------------------------------------------

#[test]
fn nested_same_tag_targets_the_correct_element() {
    let markup = r#"<html><body>
    <div data-acacia-id="a" class="outer">
      <div data-acacia-id="b" class="middle">
        <div data-acacia-id="c" class="inner">Deep</div>
      </div>
    </div>
  </body></html>"#;
    let edited = set_attribute(None, markup, "b", "class", "MIDDLE").unwrap();
    let (before, after) = diff_region(markup, &edited);
    assert_eq!(before, "middle");
    assert_eq!(after, "MIDDLE");
    // The outer and inner divs are untouched.
    assert!(edited.contains("class=\"outer\""));
    assert!(edited.contains("class=\"inner\""));

    let deep = set_text(None, markup, "c", "Buried").unwrap();
    let (before, after) = diff_region(markup, &deep);
    assert_eq!(before, "Deep");
    assert_eq!(after, "Buried");
}

// --- void / self-closing -------------------------------------------------

#[test]
fn void_element_set_and_remove_attribute() {
    let markup = r#"<html><body>
    <img data-acacia-id="logo" src="ui/logo.png" />
    <input data-acacia-id="chat" type="text"/>
  </body></html>"#;

    let edited = set_attribute(None, markup, "logo", "alt", "Logo").unwrap();
    assert!(edited.contains("<img data-acacia-id=\"logo\" src=\"ui/logo.png\" alt=\"Logo\" />"));
    // The attribute is inserted before the self-closing `/>`; nothing else moves.
    assert_eq!(edited.replace(" alt=\"Logo\"", ""), markup);

    let compact = set_attribute(None, markup, "chat", "placeholder", "Say...").unwrap();
    assert!(
        compact.contains("<input data-acacia-id=\"chat\" type=\"text\" placeholder=\"Say...\"/>")
    );

    // remove_attribute exactly undoes set_attribute, proving byte-identity.
    let restored = remove_attribute(None, &edited, "logo", "alt").unwrap();
    assert_eq!(restored, markup);
}

// --- comments + doctype adjacency ---------------------------------------

#[test]
fn comments_and_doctype_survive_edits() {
    let edited = set_attribute(None, SMALL, "title", "class", "hero").unwrap();
    assert!(edited.starts_with("<!doctype html>\n<!-- small hud fixture -->\n"));
    assert!(edited.contains("#panel { padding: 8px; }"));
    assert!(edited.contains(".primary { color: #fff; }"));
}

// --- insert_element ------------------------------------------------------
