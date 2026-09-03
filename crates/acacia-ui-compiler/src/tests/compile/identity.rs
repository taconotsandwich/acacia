//! Identities and text slots, once expansion has copied them.

use acacia_ui_core::compiled::{CompiledNodeId, CompiledUiDocument};

use super::{body_children, compile, document, kinds};
use crate::diagnostic::UiCompileErrorKind;

/// A component whose body names one element and reads one parameter.
const ROW: &str = "<ui-component name=\"row\">\
     <ui-param name=\"text\" default=\"zero\"></ui-param>\
     <label data-acacia-id=\"caption\">$text</label>\
     </ui-component>";

/// A component whose text a binding writes and a use site fills.
const CAPTION: &str = "<ui-component name=\"caption\">\
     <label data-bind-text=\"score\"><ui-slot></ui-slot></label>\
     </ui-component>";

/// The text one element's writable slot holds.
fn slot_text<'a>(compiled: &'a CompiledUiDocument, element: CompiledNodeId) -> Option<&'a str> {
    let slot = compiled.text_slot(element)?;
    compiled.text(slot.text?)
}

/// Every identity in `compiled`, as its scope names it: the component and use
/// site of each instance it was expanded through, outermost first, and the
/// name the author wrote. Nothing here is a position in the node table.
fn identities(compiled: &CompiledUiDocument) -> Vec<(Vec<(&str, u32)>, &str)> {
    compiled
        .local_ids()
        .iter()
        .map(|local_id| {
            let path = compiled
                .instance_path(local_id.element)
                .iter()
                .map(|instance| {
                    let instance = compiled.instance(*instance).expect("the instance resolves");
                    (compiled.string(instance.component), instance.line)
                })
                .collect();
            (path, compiled.string(local_id.name))
        })
        .collect()
}

#[test]
fn each_expansion_scopes_the_identities_of_the_component_body() {
    let compiled = compile(&document(
        ROW,
        "<ui-use component=\"row\" text=\"one\"></ui-use>\
         <ui-use component=\"row\" text=\"two\"></ui-use>",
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
    assert_eq!(
        compiled.element_by_local_id_in(Some(one), "caption"),
        Some(first)
    );
    assert_eq!(
        compiled.element_by_local_id_in(Some(two), "caption"),
        Some(second)
    );
    assert_eq!(
        compiled.element_by_local_id("caption"),
        None,
        "the component body named it, not the document"
    );
    assert_eq!(compiled.local_ids().len(), 2);
}

#[test]
fn one_authored_element_owns_an_identity_across_the_whole_source() {
    let errors = compile(&document(
        ROW,
        "<div data-acacia-id=\"caption\"></div><ui-use component=\"row\"></ui-use>",
    ))
    .expect_err("the document and the row body cannot both name caption");

    assert_eq!(
        kinds(&errors),
        [UiCompileErrorKind::DuplicateLocalId {
            value: "caption".to_owned()
        }],
        "a definition and the document that uses it are one source file"
    );
}

#[test]
fn an_identity_a_body_declares_twice_is_reported_once() {
    let definition = "<ui-component name=\"card\">\
         <div data-acacia-id=\"tag\"></div><span data-acacia-id=\"tag\"></span>\
         </ui-component>";
    let errors = compile(&document(
        definition,
        "<ui-use component=\"card\"></ui-use><ui-use component=\"card\"></ui-use>",
    ))
    .expect_err("one expansion cannot hold the name twice");

    assert_eq!(
        kinds(&errors),
        [UiCompileErrorKind::DuplicateLocalId {
            value: "tag".to_owned()
        }],
        "a body read twice is one authored mistake"
    );
}

#[test]
fn projected_content_cannot_reclaim_an_identity_the_component_declared() {
    let definition = "<ui-component name=\"card\">\
         <div data-acacia-id=\"tag\"><ui-slot></ui-slot></div>\
         </ui-component>";
    let errors = compile(&document(
        definition,
        "<ui-use component=\"card\"><span data-acacia-id=\"tag\"></span></ui-use>",
    ))
    .expect_err("the projected span lands in the scope the div already named");

    assert_eq!(
        kinds(&errors),
        [UiCompileErrorKind::DuplicateLocalId {
            value: "tag".to_owned()
        }]
    );
}

#[test]
fn a_text_slot_follows_a_component_body_into_every_expansion() {
    let definition = "<ui-component name=\"row\">\
         <ui-param name=\"text\" default=\"zero\"></ui-param>\
         <label data-bind-text=\"score\">$text</label>\
         </ui-component>";
    let compiled = compile(&document(
        definition,
        "<ui-use component=\"row\"></ui-use>\
         <ui-use component=\"row\" text=\"nine\"></ui-use>",
    ))
    .expect("the document compiles");

    let [first, second] = body_children(&compiled)[..] else {
        panic!("each use site expands to one label");
    };
    assert_eq!(compiled.text_slots().len(), 2);
    assert_eq!(slot_text(&compiled, first), Some("zero"));
    assert_eq!(slot_text(&compiled, second), Some("nine"));
    assert_eq!(
        compiled.bindings().len(),
        2,
        "each expansion binds the element it holds, not the one the author wrote"
    );
}

#[test]
fn text_projected_into_a_slot_is_what_a_text_binding_writes() {
    let compiled = compile(&document(
        CAPTION,
        "<ui-use component=\"caption\">0</ui-use><ui-use component=\"caption\"></ui-use>",
    ))
    .expect("projected text is a writable slot");

    let [filled, unfilled] = body_children(&compiled)[..] else {
        panic!("each use site expands to one label");
    };
    assert_eq!(slot_text(&compiled, filled), Some("0"));
    assert!(
        compiled
            .text_slot(unfilled)
            .is_some_and(|slot| slot.text.is_none()),
        "a slot no one filled leaves nothing to lose"
    );
}

#[test]
fn a_binding_cannot_replace_the_mixed_content_a_use_site_projected() {
    let errors = compile(&document(
        CAPTION,
        "<ui-use component=\"caption\">score <span>0</span></ui-use>",
    ))
    .expect_err("writing the text would delete the projected span");

    assert_eq!(
        kinds(&errors),
        [UiCompileErrorKind::TextSlotRequired {
            attribute: "data-bind-text".to_owned(),
            tag: "label".to_owned()
        }]
    );
}

#[test]
fn identities_survive_reimport_and_an_edit_that_leaves_them_alone() {
    let authored = concat!(
        "<html>\n<body>\n",
        "<ui-component name=\"row\">\n",
        "<ui-param name=\"text\" default=\"zero\"></ui-param>\n",
        "<label data-acacia-id=\"caption\">$text</label>\n",
        "</ui-component>\n",
        "<ui-use component=\"row\" text=\"one\"></ui-use>\n",
        "<ui-use component=\"row\" text=\"two\"></ui-use>\n",
        "</body>\n</html>\n"
    );
    let edited = authored.replace(
        "text=\"one\"></ui-use>",
        "text=\"one\"></ui-use><div class=\"spacer\"></div>",
    );
    let first = compile(authored).expect("the document compiles");
    let again = compile(authored).expect("the same source compiles the same way");
    let spaced = compile(&edited).expect("the edited document compiles");

    assert_eq!(
        identities(&first),
        [(vec![("row", 7)], "caption"), (vec![("row", 8)], "caption")],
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
    assert_ne!(
        first.local_ids()[1].element,
        spaced.local_ids()[1].element,
        "the second label moved down the node table and kept its identity"
    );
}
