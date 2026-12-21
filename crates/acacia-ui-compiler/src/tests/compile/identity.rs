//! Identities and text slots, once expansion has copied them.

use acacia_ui_core::node_document::{UINodeDocument, UINodeKind};
use uuid::Uuid;

use super::{body_children, compile, document, kinds};
use crate::diagnostic::UICompileErrorKind;

/// A component whose body names one element and reads one parameter.
const ROW: &str = "<acacia-component name=\"x-row\">\
     <acacia-param name=\"text\" default=\"zero\"></acacia-param>\
     <label acacia-id=\"caption\">$text</label>\
     </acacia-component>";

/// A component whose text a binding writes and a use site fills.
const CAPTION: &str = "<acacia-component name=\"x-caption\">\
     <label acacia-bind-text=\"score\"><slot></slot></label>\
     </acacia-component>";

/// The text one element's writable slot holds.
fn slot_text(compiled: &UINodeDocument, element: Uuid) -> Option<&str> {
    let slot = compiled.text_slot(element)?;
    compiled.text(slot.text?)
}

fn local_ids(compiled: &UINodeDocument) -> Vec<(Uuid, &str)> {
    compiled
        .nodes
        .iter()
        .filter_map(|node| match &node.kind {
            UINodeKind::Element(element) => element.local_id.as_deref().map(|name| (node.id, name)),
            UINodeKind::Text(_) => None,
        })
        .collect()
}

/// Every identity in `compiled`, as its scope names it: the component and use
/// site of each instance it was expanded through, outermost first, and the
/// name the author wrote. Nothing here is a position in the node table.
fn identities(compiled: &UINodeDocument) -> Vec<(Vec<(&str, u32)>, &str)> {
    local_ids(compiled)
        .into_iter()
        .map(|(element, name)| {
            let path = compiled
                .instance_path(element)
                .iter()
                .map(|instance| {
                    let instance = compiled.instance(*instance).expect("the instance resolves");
                    (instance.component.as_str(), instance.source.line)
                })
                .collect();
            (path, name)
        })
        .collect()
}

#[test]
fn each_expansion_scopes_the_identities_of_the_component_body() {
    let compiled = compile(&document(
        ROW,
        "<x-row text=\"one\"></x-row>\
         <x-row text=\"two\"></x-row>",
    ))
    .expect("the document compiles");

    let [first, second] = body_children(&compiled)[..] else {
        panic!("each use site expands to one label");
    };
    let [one] = compiled.instance_path(first)[..] else {
        panic!("the first label stands in one instance");
    };
    let [two] = compiled.instance_path(second)[..] else {
        panic!("the second label stands in one instance");
    };
    assert_eq!(compiled.element_by_local_id_in(Some(one), "caption"), Some(first));
    assert_eq!(compiled.element_by_local_id_in(Some(two), "caption"), Some(second));
    assert_eq!(
        compiled.element_by_local_id("caption"),
        None,
        "the component body named it, not the document"
    );
    assert_eq!(local_ids(&compiled).len(), 2);
}

#[test]
fn one_authored_element_owns_an_identity_across_the_whole_source() {
    let errors = compile(&document(ROW, "<div acacia-id=\"caption\"></div><x-row></x-row>"))
        .expect_err("the document and the row body cannot both name caption");

    assert_eq!(
        kinds(&errors),
        [UICompileErrorKind::DuplicateLocalId {
            value: "caption".to_owned()
        }],
        "a definition and the document that uses it are one source file"
    );
}

#[test]
fn an_identity_a_body_declares_twice_is_reported_once() {
    let definition = "<acacia-component name=\"x-card\">\
         <div acacia-id=\"tag\"></div><span acacia-id=\"tag\"></span>\
         </acacia-component>";
    let errors = compile(&document(definition, "<x-card></x-card><x-card></x-card>"))
        .expect_err("one expansion cannot hold the name twice");

    assert_eq!(
        kinds(&errors),
        [UICompileErrorKind::DuplicateLocalId {
            value: "tag".to_owned()
        }],
        "a body read twice is one authored mistake"
    );
}

#[test]
fn projected_content_cannot_reclaim_an_identity_the_component_declared() {
    let definition = "<acacia-component name=\"x-card\">\
         <div acacia-id=\"tag\"><slot></slot></div>\
         </acacia-component>";
    let errors = compile(&document(
        definition,
        "<x-card><span acacia-id=\"tag\"></span></x-card>",
    ))
    .expect_err("the projected span lands in the scope the div already named");

    assert_eq!(
        kinds(&errors),
        [UICompileErrorKind::DuplicateLocalId {
            value: "tag".to_owned()
        }]
    );
}

#[test]
fn a_text_slot_follows_a_component_body_into_every_expansion() {
    let definition = "<acacia-component name=\"x-row\">\
         <acacia-param name=\"text\" default=\"zero\"></acacia-param>\
         <label acacia-bind-text=\"score\">$text</label>\
         </acacia-component>";
    let compiled = compile(&document(
        definition,
        "<x-row></x-row>\
         <x-row text=\"nine\"></x-row>",
    ))
    .expect("the document compiles");

    let [first, second] = body_children(&compiled)[..] else {
        panic!("each use site expands to one label");
    };
    assert_eq!(compiled.text_slots().len(), 2);
    assert_eq!(slot_text(&compiled, first), Some("zero"));
    assert_eq!(slot_text(&compiled, second), Some("nine"));
    assert_eq!(
        compiled.bindings.len(),
        2,
        "each expansion binds the element it holds, not the one the author wrote"
    );
}

#[test]
fn text_projected_into_a_slot_is_what_a_text_binding_writes() {
    let compiled = compile(&document(CAPTION, "<x-caption>0</x-caption><x-caption></x-caption>"))
        .expect("projected text is a writable slot");

    let [filled, unfilled] = body_children(&compiled)[..] else {
        panic!("each use site expands to one label");
    };
    assert_eq!(slot_text(&compiled, filled), Some("0"));
    assert!(
        compiled.text_slot(unfilled).is_some_and(|slot| slot.text.is_none()),
        "a slot no one filled leaves nothing to lose"
    );
}

#[test]
fn a_binding_cannot_replace_the_mixed_content_a_use_site_projected() {
    let errors = compile(&document(CAPTION, "<x-caption>score <span>0</span></x-caption>"))
        .expect_err("writing the text would delete the projected span");

    assert_eq!(
        kinds(&errors),
        [UICompileErrorKind::TextSlotRequired {
            attribute: "acacia-bind-text".to_owned(),
            tag: "label".to_owned()
        }]
    );
}

#[test]
fn identities_survive_reimport_and_an_edit_that_leaves_them_alone() {
    let authored = concat!(
        "<html>\n<body>\n",
        "<acacia-component name=\"x-row\">\n",
        "<acacia-param name=\"text\" default=\"zero\"></acacia-param>\n",
        "<label acacia-id=\"caption\">$text</label>\n",
        "</acacia-component>\n",
        "<x-row text=\"one\"></x-row>\n",
        "<x-row text=\"two\"></x-row>\n",
        "</body>\n</html>\n"
    );
    let edited = authored.replace(
        "text=\"one\"></x-row>",
        "text=\"one\"></x-row><span class=\"spacer\"></span>",
    );
    let first = compile(authored).expect("the document compiles");
    let again = compile(authored).expect("the same source compiles the same way");
    let spaced = compile(&edited).expect("the edited document compiles");

    assert_eq!(
        identities(&first),
        [(vec![("x-row", 7)], "caption"), (vec![("x-row", 8)], "caption")],
        "one authored identity, told apart by the use site that expanded it"
    );
    assert_eq!(
        identities(&again),
        identities(&first),
        "reimporting a document is not renaming what it holds"
    );
    assert_eq!(
        identities(&spaced),
        identities(&first),
        "an edit elsewhere moves nodes, not the identities of other elements"
    );
    let first_pos = first
        .nodes
        .iter()
        .position(|node| node.id == local_ids(&first)[1].0)
        .unwrap();
    let spaced_pos = spaced
        .nodes
        .iter()
        .position(|node| node.id == local_ids(&spaced)[1].0)
        .unwrap();
    assert_ne!(
        first_pos, spaced_pos,
        "the second label moved down the node table and kept its identity"
    );
}
