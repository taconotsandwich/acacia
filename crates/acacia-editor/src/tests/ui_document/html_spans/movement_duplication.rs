use super::*;

#[test]
fn move_element_reorders_siblings() {
    // Move quit before start; only the two touched regions differ.
    let edited = move_element(None, SMALL, "quit", "start", InsertPosition::Before).unwrap();
    assert!(edited.contains(
        "      <button data-acacia-id=\"quit\">Quit</button>\n      <button data-acacia-id=\"start\" class=\"primary\">Start</button>\n    </panel>"
    ));
    // The style block and prolog are untouched.
    assert!(edited.starts_with("<!doctype html>"));
    assert!(edited.contains("#panel { padding: 8px; }"));
    let mut ids = document_ids(&edited);
    ids.sort();
    assert_eq!(ids, vec!["panel", "quit", "start", "title"]);
}

#[test]
fn move_element_before_inline_target_reparents_without_escaping_parent() {
    let markup = r#"<html><body><panel data-acacia-id="left"><label data-acacia-id="moving">Moving</label></panel><panel data-acacia-id="right"><label data-acacia-id="target">Target</label><label data-acacia-id="last">Last</label></panel></body></html>"#;
    let edited = move_element(None, markup, "moving", "target", InsertPosition::Before).unwrap();

    assert_eq!(
        edited,
        r#"<html><body><panel data-acacia-id="left"></panel><panel data-acacia-id="right"><label data-acacia-id="moving">Moving</label><label data-acacia-id="target">Target</label><label data-acacia-id="last">Last</label></panel></body></html>"#
    );
    assert!(child_ids(&edited, "left").is_empty());
    assert_eq!(
        child_ids(&edited, "right"),
        vec!["moving", "target", "last"]
    );
}

#[test]
fn move_element_reparents_into_another_element() {
    let markup = r#"<html><body>
    <panel data-acacia-id="left">
      <label data-acacia-id="item">Item</label>
    </panel>
    <panel data-acacia-id="right">
      <label data-acacia-id="anchor">Anchor</label>
    </panel>
  </body></html>"#;
    let edited = move_element(None, markup, "item", "right", InsertPosition::Into).unwrap();
    // `item` now lives under `right`.
    assert!(child_ids(&edited, "right").iter().any(|id| id == "item"));
    assert!(child_ids(&edited, "left").iter().all(|id| id != "item"));
}

#[test]
fn move_element_into_own_subtree_is_rejected() {
    let err = move_element(None, SMALL, "panel", "title", InsertPosition::Into).unwrap_err();
    assert!(matches!(err, HtmlSpanError::MoveIntoOwnSubtree(_)));
}

#[test]
fn missing_element_is_reported() {
    let err = set_attribute(None, SMALL, "ghost", "class", "x").unwrap_err();
    assert!(matches!(err, HtmlSpanError::MissingElement(_)));
}

// --- duplicate_element ---------------------------------------------------

#[test]
fn duplicate_element_inserts_copy_after_original() {
    let (edited, new_id) = duplicate_element(None, SMALL, "start").unwrap();
    assert_eq!(new_id, "start-copy");
    // The copy is the immediate following sibling; removing exactly the inserted
    // block restores the original byte-for-byte.
    let insertion =
        "\n      <button data-acacia-id=\"start-copy\" class=\"primary\">Start</button>";
    assert_eq!(edited.replace(insertion, ""), SMALL);
    // doctype, comment, and inline style survive.
    assert!(edited.starts_with("<!doctype html>\n<!-- small hud fixture -->\n"));
    assert!(edited.contains("#panel { padding: 8px; }"));
    check(None, &edited).unwrap();
}

#[test]
fn duplicate_subtree_restamps_every_descendant_id() {
    let markup = r#"<html><body>
    <panel data-acacia-id="group" class="row">
      <label data-acacia-id="name">Explorer</label>
      <img data-acacia-id="icon" src="ui/badge.png" />
    </panel>
  </body></html>"#;
    let (edited, new_id) = duplicate_element(None, markup, "group").unwrap();
    assert_eq!(new_id, "group-copy");
    check(None, &edited).unwrap();

    let ids = document_ids(&edited);
    let mut seen = std::collections::HashSet::new();
    for id in &ids {
        assert!(seen.insert(id.clone()), "id {id} must be unique");
    }
    // Originals untouched; every descendant of the copy is freshly stamped.
    for id in [
        "group",
        "name",
        "icon",
        "group-copy",
        "name-copy",
        "icon-copy",
    ] {
        assert!(ids.contains(&id.to_string()), "missing id {id}");
    }
}

#[test]
fn duplicate_element_disambiguates_when_copy_id_taken() {
    // Duplicating the same original twice must avoid the id the first copy took.
    let (once, first) = duplicate_element(None, SMALL, "start").unwrap();
    assert_eq!(first, "start-copy");
    let (twice, second) = duplicate_element(None, &once, "start").unwrap();
    assert_eq!(second, "start-copy-2");
    check(None, &twice).unwrap();

    let mut seen = std::collections::HashSet::new();
    for id in document_ids(&twice) {
        assert!(seen.insert(id.clone()), "id {id} must be unique");
    }
}

#[test]
fn duplicate_missing_element_is_reported() {
    let err = duplicate_element(None, SMALL, "ghost").unwrap_err();
    assert!(matches!(err, HtmlSpanError::MissingElement(_)));
}
