//! What a rewrite is, and what it is not.
//!
//! A rewrite moves bytes. It never asks what a document means, and it never
//! refuses one for what it says -- that judgement is the compiler's, made on
//! the bytes a rewrite hands back, by the layer above.

use acacia_ui_compiler::authored_element_is_void;

use super::*;
use crate::ui_document::html_spans::{self, HtmlSpanError};
use crate::ui_document::{
    LOCAL_ID_ATTRIBUTE, UiDocumentError, check, element_children, element_with_local_id, local_id,
    move_ui_element, ui_source,
};

/// A component filling a named slot, and an element outside it to move things
/// into. It compiles as written.
const COMPONENT: &str = r#"<html>
  <body>
    <ui-component name="row">
      <panel>
        <ui-slot></ui-slot>
        <ui-slot name="footer"></ui-slot>
      </panel>
    </ui-component>
    <ui-use component="row">
      <ui-fill slot="footer" data-acacia-id="fill">
        <label data-acacia-id="foot">Foot</label>
      </ui-fill>
    </ui-use>
    <panel data-acacia-id="outside"></panel>
  </body>
</html>
"#;

/// An image written the way HTML writes one: opened, never closed.
const VOID: &str = r#"<html>
  <body>
    <panel data-acacia-id="panel">
      <img data-acacia-id="avatar" src="project://assets/ui/avatar.png">
      <label data-acacia-id="title">Title</label>
    </panel>
  </body>
</html>
"#;

/// The elements `markup` locates, the way an edit locates them.
fn tree_of(markup: &str) -> SourceTree {
    SourceTree::scan(markup, authored_element_is_void).expect("the fixture is well formed markup")
}

/// The element `markup` names `element_id`.
fn element<'a>(tree: &'a SourceTree, element_id: &str) -> &'a Element {
    tree.find_by_attribute(LOCAL_ID_ATTRIBUTE, element_id)
        .unwrap_or_else(|| panic!("the document names {element_id}"))
}

/// The authoring identities of `element_id`'s element children, in order, as
/// the compiler reads them.
fn child_ids(markup: &str, element_id: &str) -> Vec<String> {
    let source = ui_source(markup);
    let element = element_with_local_id(&source, element_id)
        .unwrap_or_else(|| panic!("the document names {element_id}"));
    element_children(&source, element)
        .filter_map(|child| local_id(&source, child).map(str::to_owned))
        .collect()
}

#[test]
fn a_rewrite_writes_what_it_is_asked_and_says_nothing_about_what_it_means() {
    let tree = tree_of(VOID);
    let title = element(&tree, "title");

    // A label has nothing for a value binding to drive. The rewriter writes it
    // anyway: what an element may carry is not a question about bytes.
    let spliced = set_attribute(VOID, title, "data-bind-value", "level")
        .expect("writing an attribute is a splice like any other");
    assert!(spliced.contains(r#"data-bind-value="level""#));
    assert!(
        check(None, &spliced).is_err(),
        "the document the rewriter produced is one the importer refuses"
    );

    // The same edit through the identity path is refused, and the reason is
    // the compiler's own.
    let refused = html_spans::set_attribute(None, VOID, "title", "data-bind-value", "level")
        .expect_err("an edit is accepted only if the document still compiles");
    let refusal = refused.to_string();
    let HtmlSpanError::Validation { op, reason } = refused else {
        panic!("a refusal names the compile that produced it: {refusal}");
    };
    assert_eq!(op, "set_attribute");
    assert!(
        reason.contains("data-bind-value"),
        "the refusal carries what the compiler said: {reason}"
    );
}

#[test]
fn a_move_the_compiler_refuses_leaves_neither_half_of_its_splice() {
    let tree = tree_of(COMPONENT);

    // A move is two splices: the block is cut out and put back somewhere else.
    // The rewriter performs both, and the result no longer compiles.
    let spliced = relocate(
        COMPONENT,
        element(&tree, "fill"),
        element(&tree, "outside"),
        InsertPosition::Into,
    )
    .expect("both spans are there to splice");
    assert!(
        check(None, &spliced).is_err(),
        "a fill is only read directly inside a use site"
    );

    let refused = move_ui_element(None, COMPONENT, "fill", "outside", InsertPosition::Into)
        .expect_err("the editor accepts no edit the importer would reject");
    let refusal = refused.to_string();
    let UiDocumentError::Splice(HtmlSpanError::Validation { op, reason }) = refused else {
        panic!("a refused move names the compile that refused it: {refusal}");
    };
    assert_eq!(op, "move_element");
    assert!(
        reason.contains("ui-fill"),
        "the refusal carries what the compiler said: {reason}"
    );

    check(None, COMPONENT).expect("the document the editor was handed still compiles");
    assert_eq!(
        child_ids(COMPONENT, "fill"),
        ["foot"],
        "the fill still holds what the author put in it"
    );
    assert!(
        child_ids(COMPONENT, "outside").is_empty(),
        "and no half of the refused move landed"
    );
}

#[test]
fn a_rewrite_that_cannot_be_performed_hands_back_no_document() {
    let unclosed = r#"<html><body><panel data-acacia-id="p"></body></html>"#;
    let err = html_spans::set_attribute(None, unclosed, "p", "class", "root")
        .expect_err("a panel that never closes has no span to splice");
    assert!(matches!(err, HtmlSpanError::Scan(_)), "{err}");

    let tree = tree_of(VOID);
    let avatar = element(&tree, "avatar");
    let err = set_content(VOID, avatar, "text")
        .expect_err("an element closed at its own tag holds no content span");
    assert!(matches!(
        err,
        RewriteError::UnlocatableSpan { span: "text", .. }
    ));
}

#[test]
fn the_tags_a_rewrite_closes_at_their_own_tag_are_the_ones_the_engine_names() {
    for tag in ["img", "input", "br", "link"] {
        let markup = format!(
            r#"<html><body><{tag}><label data-acacia-id="after">After</label></body></html>"#
        );
        let tree = SourceTree::scan(&markup, authored_element_is_void)
            .unwrap_or_else(|err| panic!("<{tag}> closes at its own tag: {err}"));
        assert!(
            tree.find_by_attribute(LOCAL_ID_ATTRIBUTE, "after")
                .is_some(),
            "what follows <{tag}> is a sibling the rewriter can still locate"
        );
    }

    let err = SourceTree::scan(
        r#"<html><body><panel></body></html>"#,
        authored_element_is_void,
    )
    .expect_err("a panel is not closed at its own tag");
    assert!(matches!(err, RewriteError::Scan(_)), "{err}");
}

#[test]
fn an_element_written_without_a_closing_tag_is_edited_where_it_stands() {
    assert_eq!(
        child_ids(VOID, "panel"),
        ["avatar", "title"],
        "an image holds nothing that follows it"
    );

    let edited = html_spans::set_attribute(None, VOID, "title", "class", "primary")
        .expect("the label after the image is still an element to edit");
    assert!(edited.contains(r#"<label data-acacia-id="title" class="primary">Title</label>"#));
    assert_eq!(
        edited.replace(r#" class="primary""#, ""),
        VOID,
        "nothing outside the touched span moved"
    );

    let edited = html_spans::set_attribute(None, VOID, "avatar", "alt", "You")
        .expect("an image is an element like any other");
    assert!(edited.contains(
        r#"<img data-acacia-id="avatar" src="project://assets/ui/avatar.png" alt="You">"#
    ));
}
