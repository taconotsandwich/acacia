use super::{
    delete_element, duplicate_element, insert_element, insert_into_body, move_element,
    remove_attribute, set_attribute, set_text, HtmlSpanError, InsertPosition,
};
use crate::ui_document::{parse_ui_document, UiDocumentElement};

// --- helpers -------------------------------------------------------------

/// Longest common prefix and suffix stripped away, leaving the one region that
/// differs between `a` and `b`. Proves that a single splice touched exactly one
/// contiguous span: the returned pair is (original span text, replacement text).
fn diff_region<'a>(a: &'a str, b: &'a str) -> (&'a str, &'a str) {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    let max = ab.len().min(bb.len());
    let mut prefix = 0;
    while prefix < max && ab[prefix] == bb[prefix] {
        prefix += 1;
    }
    while prefix > 0 && !a.is_char_boundary(prefix) {
        prefix -= 1;
    }
    let mut suffix = 0;
    while suffix < max - prefix && ab[ab.len() - 1 - suffix] == bb[bb.len() - 1 - suffix] {
        suffix += 1;
    }
    let mut a_end = a.len() - suffix;
    let mut b_end = b.len() - suffix;
    while a_end > prefix && (!a.is_char_boundary(a_end) || !b.is_char_boundary(b_end)) {
        a_end -= 1;
        b_end -= 1;
    }
    (&a[prefix..a_end], &b[prefix..b_end])
}

fn collect_ids(element: &UiDocumentElement, out: &mut Vec<String>) {
    if !element.id.is_empty() {
        out.push(element.id.clone());
    }
    for child in &element.children {
        collect_ids(child, out);
    }
}

fn document_ids(markup: &str) -> Vec<String> {
    let root = parse_ui_document(markup).expect("fixture parses");
    let mut ids = Vec::new();
    collect_ids(&root, &mut ids);
    ids
}

/// A small, self-contained authoring document used for the focused op tests.
const SMALL: &str = r##"<!doctype html>
<!-- small hud fixture -->
<html>
  <head>
    <style>
      #panel { padding: 8px; }
      .primary { color: #fff; }
    </style>
  </head>
  <body>
    <panel data-acacia-id="panel" id="panel" class="root">
      <label data-acacia-id="title" class="primary">Title</label>
      <button data-acacia-id="start" class="primary">Start</button>
      <button data-acacia-id="quit">Quit</button>
    </panel>
  </body>
</html>
"##;

// --- set_attribute -------------------------------------------------------

#[test]
fn set_attribute_replaces_double_quoted_value() {
    let edited = set_attribute(SMALL, "start", "class", "danger").unwrap();
    let (before, after) = diff_region(SMALL, &edited);
    assert_eq!(before, "primary");
    assert_eq!(after, "danger");
    assert!(edited.contains("class=\"danger\""));
}

#[test]
fn set_attribute_replaces_single_quoted_value_preserving_quotes() {
    let markup =
        r#"<html><body><label data-acacia-id="l" class='primary'>Hi</label></body></html>"#;
    let edited = set_attribute(markup, "l", "class", "danger").unwrap();
    assert!(edited.contains("class='danger'"));
    let (before, after) = diff_region(markup, &edited);
    assert_eq!(before, "primary");
    assert_eq!(after, "danger");
}

#[test]
fn set_attribute_inserts_missing_attribute_before_close() {
    let edited = set_attribute(SMALL, "quit", "title", "Leave").unwrap();
    let (before, after) = diff_region(SMALL, &edited);
    assert_eq!(before, "");
    assert_eq!(after, " title=\"Leave\"");
    assert!(edited.contains("<button data-acacia-id=\"quit\" title=\"Leave\">Quit</button>"));
}

#[test]
fn set_attribute_escapes_special_characters() {
    let edited = set_attribute(SMALL, "quit", "title", "a & b < c \"d\"").unwrap();
    assert!(edited.contains("title=\"a &amp; b &lt; c &quot;d&quot;\""));
    // Escaped output still parses.
    parse_ui_document(&edited).unwrap();
}

#[test]
fn set_attribute_accepts_multibyte_value() {
    let edited = set_attribute(SMALL, "title", "aria-label", "Café ☕ 日本語").unwrap();
    assert!(edited.contains("aria-label=\"Café ☕ 日本語\""));
    parse_ui_document(&edited).unwrap();
    let (before, after) = diff_region(SMALL, &edited);
    assert_eq!(before, "");
    assert_eq!(after, " aria-label=\"Café ☕ 日本語\"");
}

#[test]
fn set_attribute_rejects_invalid_name() {
    let err = set_attribute(SMALL, "quit", "aria label", "x").unwrap_err();
    assert!(matches!(err, HtmlSpanError::InvalidAttributeName(_)));
}

// --- remove_attribute ----------------------------------------------------

#[test]
fn remove_attribute_drops_attribute_and_leading_space() {
    let edited = set_attribute(SMALL, "quit", "title", "Leave").unwrap();
    let restored = remove_attribute(&edited, "quit", "title").unwrap();
    assert_eq!(restored, SMALL);
}

#[test]
fn remove_attribute_absent_is_noop() {
    let restored = remove_attribute(SMALL, "quit", "title").unwrap();
    assert_eq!(restored, SMALL);
}

// --- set_text ------------------------------------------------------------

#[test]
fn set_text_replaces_leaf_text() {
    let edited = set_text(SMALL, "title", "Renamed").unwrap();
    let (before, after) = diff_region(SMALL, &edited);
    assert_eq!(before, "Title");
    assert_eq!(after, "Renamed");
}

#[test]
fn set_text_escapes_and_supports_multibyte() {
    let edited = set_text(SMALL, "title", "1 < 2 & café ☕").unwrap();
    let (before, after) = diff_region(SMALL, &edited);
    assert_eq!(before, "Title");
    assert_eq!(after, "1 &lt; 2 &amp; café ☕");
    parse_ui_document(&edited).unwrap();
}

#[test]
fn set_text_rejects_elements_with_children() {
    let err = set_text(SMALL, "panel", "nope").unwrap_err();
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
    let edited = set_attribute(markup, "b", "class", "MIDDLE").unwrap();
    let (before, after) = diff_region(markup, &edited);
    assert_eq!(before, "middle");
    assert_eq!(after, "MIDDLE");
    // The outer and inner divs are untouched.
    assert!(edited.contains("class=\"outer\""));
    assert!(edited.contains("class=\"inner\""));

    let deep = set_text(markup, "c", "Buried").unwrap();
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

    let edited = set_attribute(markup, "logo", "alt", "Logo").unwrap();
    assert!(edited.contains("<img data-acacia-id=\"logo\" src=\"ui/logo.png\" alt=\"Logo\" />"));
    // The attribute is inserted before the self-closing `/>`; nothing else moves.
    assert_eq!(edited.replace(" alt=\"Logo\"", ""), markup);

    let compact = set_attribute(markup, "chat", "placeholder", "Say...").unwrap();
    assert!(
        compact.contains("<input data-acacia-id=\"chat\" type=\"text\" placeholder=\"Say...\"/>")
    );

    // remove_attribute exactly undoes set_attribute, proving byte-identity.
    let restored = remove_attribute(&edited, "logo", "alt").unwrap();
    assert_eq!(restored, markup);
}

// --- comments + doctype adjacency ---------------------------------------

#[test]
fn comments_and_doctype_survive_edits() {
    let edited = set_attribute(SMALL, "title", "class", "hero").unwrap();
    assert!(edited.starts_with("<!doctype html>\n<!-- small hud fixture -->\n"));
    assert!(edited.contains("#panel { padding: 8px; }"));
    assert!(edited.contains(".primary { color: #fff; }"));
}

// --- insert_element ------------------------------------------------------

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

#[test]
fn move_element_reorders_siblings() {
    // Move quit before start; only the two touched regions differ.
    let edited = move_element(SMALL, "quit", "start", InsertPosition::Before).unwrap();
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
    let edited = move_element(markup, "moving", "target", InsertPosition::Before).unwrap();

    assert_eq!(
        edited,
        r#"<html><body><panel data-acacia-id="left"></panel><panel data-acacia-id="right"><label data-acacia-id="moving">Moving</label><label data-acacia-id="target">Target</label><label data-acacia-id="last">Last</label></panel></body></html>"#
    );
    let root = parse_ui_document(&edited).unwrap();
    let left = find_child(&root, "left").expect("left panel");
    assert!(left.children.is_empty());
    let right = find_child(&root, "right").expect("right panel");
    assert_eq!(
        right
            .children
            .iter()
            .map(|child| child.id.as_str())
            .collect::<Vec<_>>(),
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
    let edited = move_element(markup, "item", "right", InsertPosition::Into).unwrap();
    let root = parse_ui_document(&edited).unwrap();
    // `item` now lives under `right`.
    let right = find_child(&root, "right").expect("right panel");
    assert!(right.children.iter().any(|c| c.id == "item"));
    let left = find_child(&root, "left").expect("left panel");
    assert!(left.children.iter().all(|c| c.id != "item"));
}

#[test]
fn move_element_into_own_subtree_is_rejected() {
    let err = move_element(SMALL, "panel", "title", InsertPosition::Into).unwrap_err();
    assert!(matches!(err, HtmlSpanError::MoveIntoOwnSubtree(_)));
}

#[test]
fn missing_element_is_reported() {
    let err = set_attribute(SMALL, "ghost", "class", "x").unwrap_err();
    assert!(matches!(err, HtmlSpanError::MissingElement(_)));
}

// --- duplicate_element ---------------------------------------------------

#[test]
fn duplicate_element_inserts_copy_after_original() {
    let (edited, new_id) = duplicate_element(SMALL, "start").unwrap();
    assert_eq!(new_id, "start-copy");
    // The copy is the immediate following sibling; removing exactly the inserted
    // block restores the original byte-for-byte.
    let insertion =
        "\n      <button data-acacia-id=\"start-copy\" class=\"primary\">Start</button>";
    assert_eq!(edited.replace(insertion, ""), SMALL);
    // doctype, comment, and inline style survive.
    assert!(edited.starts_with("<!doctype html>\n<!-- small hud fixture -->\n"));
    assert!(edited.contains("#panel { padding: 8px; }"));
    parse_ui_document(&edited).unwrap();
}

#[test]
fn duplicate_subtree_restamps_every_descendant_id() {
    let markup = r#"<html><body>
    <panel data-acacia-id="group" class="row">
      <label data-acacia-id="name">Explorer</label>
      <img data-acacia-id="icon" src="ui/badge.png" />
    </panel>
  </body></html>"#;
    let (edited, new_id) = duplicate_element(markup, "group").unwrap();
    assert_eq!(new_id, "group-copy");
    parse_ui_document(&edited).unwrap();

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
    let (once, first) = duplicate_element(SMALL, "start").unwrap();
    assert_eq!(first, "start-copy");
    let (twice, second) = duplicate_element(&once, "start").unwrap();
    assert_eq!(second, "start-copy-2");
    parse_ui_document(&twice).unwrap();

    let mut seen = std::collections::HashSet::new();
    for id in document_ids(&twice) {
        assert!(seen.insert(id.clone()), "id {id} must be unique");
    }
}

#[test]
fn duplicate_missing_element_is_reported() {
    let err = duplicate_element(SMALL, "ghost").unwrap_err();
    assert!(matches!(err, HtmlSpanError::MissingElement(_)));
}

fn find_child<'a>(element: &'a UiDocumentElement, id: &str) -> Option<&'a UiDocumentElement> {
    if element.id == id {
        return Some(element);
    }
    for child in &element.children {
        if let Some(found) = find_child(child, id) {
            return Some(found);
        }
    }
    None
}

// --- large fixture + randomized round trip ------------------------------

#[test]
fn scans_large_fixture_and_preserves_anchors() {
    parse_ui_document(HUD).expect("hud fixture is a valid authoring document");
    let edited = set_attribute(HUD, "health-label", "class", "label bright").unwrap();
    assert!(edited.starts_with("<!doctype html>"));
    assert!(edited.contains("/* keep this comment verbatim */"));
    assert!(edited.contains("#hud-root { display: flex; flex-direction: column; }"));
}

/// A deterministic op sequence over the large fixture. Every accepted splice
/// must reparse, keep ids unique, and leave the doctype, the inline `<style>`
/// block, and the body comment byte-identical.
#[test]
fn randomized_op_sequence_round_trips() {
    const STYLE_ANCHOR: &str = "#hud-root { display: flex; flex-direction: column; }";
    const COMMENT_ANCHOR: &str = "<!-- action bar buttons -->";
    let attr_names = ["class", "title", "data-role", "aria-label"];

    let mut rng = Rng::new(0x9E3779B97F4A7C15);
    let mut state = HUD.to_string();
    let mut generated = 0usize;
    let mut applied = 0usize;

    for _ in 0..400 {
        let ids = document_ids(&state);
        if ids.is_empty() {
            break;
        }
        let target = ids[rng.below(ids.len())].clone();
        let next = match rng.below(6) {
            0 => {
                let name = attr_names[rng.below(attr_names.len())];
                set_attribute(&state, &target, name, &format!("v{}", rng.below(1000)))
            }
            1 => {
                let name = attr_names[rng.below(attr_names.len())];
                remove_attribute(&state, &target, name)
            }
            2 => set_text(&state, &target, &format!("text {}", rng.below(1000))),
            3 => {
                generated += 1;
                let fragment = if rng.below(2) == 0 {
                    format!(
                        "<label data-acacia-id=\"gen-{generated}\" class=\"gen\">G{generated}</label>"
                    )
                } else {
                    format!(
                        "<panel data-acacia-id=\"genp-{generated}\">\n<label data-acacia-id=\"genl-{generated}\">L{generated}</label>\n</panel>"
                    )
                };
                let position = pick_position(&mut rng);
                insert_element(&state, &target, position, &fragment)
            }
            4 => delete_element(&state, &target),
            _ => {
                if ids.len() < 2 {
                    continue;
                }
                let other = ids[rng.below(ids.len())].clone();
                move_element(&state, &target, &other, pick_position(&mut rng))
            }
        };

        if let Ok(next) = next {
            parse_ui_document(&next).expect("every accepted splice reparses");
            let mut seen = std::collections::HashSet::new();
            for id in document_ids(&next) {
                assert!(seen.insert(id.clone()), "ids stay unique after {id}");
            }
            assert!(next.starts_with("<!doctype html>"), "doctype preserved");
            assert!(next.contains(STYLE_ANCHOR), "inline style block preserved");
            assert!(next.contains(COMMENT_ANCHOR), "body comment preserved");
            state = next;
            applied += 1;
        }
    }

    assert!(
        applied > 40,
        "expected many accepted splices, got {applied}"
    );
    parse_ui_document(&state).expect("final document is valid");
}

/// A tiny deterministic PRNG (SplitMix64) so the randomized sequence is
/// reproducible without pulling in a dependency.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Rng(seed)
    }

    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E3779B97F4A7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next_u64() % n as u64) as usize
    }
}

fn pick_position(rng: &mut Rng) -> InsertPosition {
    match rng.below(3) {
        0 => InsertPosition::Before,
        1 => InsertPosition::After,
        _ => InsertPosition::Into,
    }
}

/// A synthetic, multi-hundred-line HUD document: nested panels, buttons with
/// classes, an inline `<style>` block with a comment, a doctype, and body
/// comments. Written by hand for these tests; not copied from any project.
const HUD: &str = r##"<!doctype html>
<!-- synthetic browser-quest-style HUD fixture -->
<html>
  <head>
    <style>
      /* keep this comment verbatim */
      #hud-root { display: flex; flex-direction: column; }
      .panel { padding: 8px; background-color: rgba(20, 20, 20, 0.8); }
      .bar { height: 12px; border-radius: 4px; }
      .bar.health { background-color: #d33; }
      .bar.mana { background-color: #36c; }
      .label { color: #ffffff; font-size: 14px; }
      .button { min-width: 96px; cursor: pointer; }
      .slot { width: 48px; height: 48px; }
      .row { display: flex; gap: 6px; }
    </style>
  </head>
  <body>
    <panel data-acacia-id="hud-root" id="hud-root" class="panel root">
      <!-- top status bar -->
      <panel data-acacia-id="top-bar" class="panel row">
        <label data-acacia-id="health-label" class="label">Health</label>
        <div data-acacia-id="health-bar" class="bar health"></div>
        <label data-acacia-id="mana-label" class="label">Mana</label>
        <div data-acacia-id="mana-bar" class="bar mana"></div>
        <span data-acacia-id="level" class="label">Level 1</span>
      </panel>
      <!-- minimap -->
      <panel data-acacia-id="minimap-panel" class="panel">
        <div data-acacia-id="minimap" class="minimap"></div>
        <img data-acacia-id="minimap-frame" class="frame" src="ui/minimap.png" />
      </panel>
      <!-- inventory grid -->
      <panel data-acacia-id="inventory" class="panel">
        <label data-acacia-id="inventory-title" class="label">Inventory</label>
        <panel data-acacia-id="inventory-grid" class="row">
          <panel data-acacia-id="slot-1" class="slot">
            <img data-acacia-id="slot-icon-1" class="icon" src="ui/items/sword.png" />
            <span data-acacia-id="slot-count-1" class="label">1</span>
          </panel>
          <panel data-acacia-id="slot-2" class="slot">
            <img data-acacia-id="slot-icon-2" class="icon" src="ui/items/shield.png" />
            <span data-acacia-id="slot-count-2" class="label">1</span>
          </panel>
          <panel data-acacia-id="slot-3" class="slot">
            <img data-acacia-id="slot-icon-3" class="icon" src="ui/items/potion.png" />
            <span data-acacia-id="slot-count-3" class="label">4</span>
          </panel>
          <panel data-acacia-id="slot-4" class="slot">
            <img data-acacia-id="slot-icon-4" class="icon" src="ui/items/bow.png" />
            <span data-acacia-id="slot-count-4" class="label">1</span>
          </panel>
          <panel data-acacia-id="slot-5" class="slot">
            <img data-acacia-id="slot-icon-5" class="icon" src="ui/items/gem.png" />
            <span data-acacia-id="slot-count-5" class="label">9</span>
          </panel>
          <panel data-acacia-id="slot-6" class="slot">
            <img data-acacia-id="slot-icon-6" class="icon" src="ui/items/key.png" />
            <span data-acacia-id="slot-count-6" class="label">2</span>
          </panel>
        </panel>
      </panel>
      <!-- achievements list -->
      <panel data-acacia-id="achievements" class="panel">
        <label data-acacia-id="achievements-title" class="label">Achievements</label>
        <panel data-acacia-id="ach-1" class="row">
          <label data-acacia-id="ach-name-1" class="label">Explorer</label>
          <label data-acacia-id="ach-desc-1" class="label">Visit 10 zones</label>
        </panel>
        <panel data-acacia-id="ach-2" class="row">
          <label data-acacia-id="ach-name-2" class="label">Collector</label>
          <label data-acacia-id="ach-desc-2" class="label">Find 20 items</label>
        </panel>
        <panel data-acacia-id="ach-3" class="row">
          <label data-acacia-id="ach-name-3" class="label">Slayer</label>
          <label data-acacia-id="ach-desc-3" class="label">Defeat the boss</label>
        </panel>
        <panel data-acacia-id="ach-4" class="row">
          <label data-acacia-id="ach-name-4" class="label">Survivor</label>
          <label data-acacia-id="ach-desc-4" class="label">Reach level 20</label>
        </panel>
        <panel data-acacia-id="ach-5" class="row">
          <label data-acacia-id="ach-name-5" class="label">Merchant</label>
          <label data-acacia-id="ach-desc-5" class="label">Sell 50 items</label>
        </panel>
      </panel>
      <!-- chat dock -->
      <panel data-acacia-id="chat" class="panel">
        <div data-acacia-id="chat-log" class="log"></div>
        <input data-acacia-id="chat-input" class="input" type="text" placeholder="Say something..." />
        <button data-acacia-id="chat-send" class="button primary">Send</button>
      </panel>
      <!-- action bar buttons -->
      <panel data-acacia-id="action-bar" class="panel row">
        <button data-acacia-id="btn-1" class="button">Attack</button>
        <button data-acacia-id="btn-2" class="button">Defend</button>
        <button data-acacia-id="btn-3" class="button">Cast</button>
        <button data-acacia-id="btn-4" class="button">Item</button>
        <button data-acacia-id="btn-5" class="button">Flee</button>
        <button data-acacia-id="btn-6" class='button'>Rest</button>
      </panel>
    </panel>
  </body>
</html>
"##;
