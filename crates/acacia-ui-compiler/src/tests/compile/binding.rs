//! Bindings: what an element offers, and the named slot a consumer writes.

use acacia_ui_api::UiBindingId;
use acacia_ui_core::compiled::{CompiledBindingKind, CompiledBindingTarget, CompiledUiDocument};

use super::{compile, document, kinds};
use crate::diagnostic::{UiCompileErrorKind, UiCompileErrors};

/// The document `markup` is the body of.
fn body(markup: &str) -> Result<CompiledUiDocument, UiCompileErrors> {
    compile(&document("", markup))
}

/// The kind the one binding in `markup` compiles to.
fn kind(markup: &str) -> CompiledBindingKind {
    let compiled = body(markup).expect("the document compiles");
    let binding = compiled.bindings()[0];
    compiled
        .binding_slot_of(&binding)
        .expect("the binding names a slot")
        .kind
}

#[test]
fn a_numeric_field_value_is_a_number_and_multiline_values_are_text() {
    assert_eq!(
        kind(r#"<input type="number" data-bind-value="quantity">"#),
        CompiledBindingKind::Number
    );
    assert_eq!(
        kind(r#"<textarea data-bind-value="message"></textarea>"#),
        CompiledBindingKind::Text
    );
}

#[test]
fn a_text_binding_needs_an_unambiguous_slot() {
    let document =
        body(r#"<label data-bind-text="score">0</label>"#).expect("a text slot binding compiles");
    let binding = document.bindings()[0];
    assert_eq!(binding.target, CompiledBindingTarget::Text);
    let slot = document
        .binding_slot_of(&binding)
        .expect("the binding names a slot");
    assert_eq!(document.string(slot.name), "score");

    let errors = body(r#"<p data-bind-text="score">a<span>b</span></p>"#)
        .expect_err("mixed content has no writable slot");
    assert_eq!(
        kinds(&errors),
        [UiCompileErrorKind::TextSlotRequired {
            attribute: "data-bind-text".to_owned(),
            tag: "p".to_owned()
        }]
    );
}

#[test]
fn binding_names_must_name_exactly_one_thing() {
    let errors = body(concat!(
        "<input data-bind-value=\"\">",
        "<input data-bind-value=\"two names\">"
    ))
    .expect_err("both bindings are unusable");

    assert_eq!(
        kinds(&errors),
        [
            UiCompileErrorKind::EmptyBindingName {
                attribute: "data-bind-value".to_owned()
            },
            UiCompileErrorKind::InvalidBindingName {
                attribute: "data-bind-value".to_owned(),
                value: "two names".to_owned()
            },
        ]
    );
}

#[test]
fn binding_attributes_leave_the_attribute_table() {
    let document =
        body(r#"<input name="hp" data-bind-value="health">"#).expect("the input compiles");
    let input = document.element(document.root()).unwrap().children[0];
    let names: Vec<&str> = document
        .element(input)
        .unwrap()
        .attributes
        .iter()
        .map(|attribute| document.string(attribute.name))
        .collect();

    assert_eq!(names, ["name"], "a binding is a slot, not an attribute");
    assert_eq!(document.bindings().len(), 1);
}

#[test]
fn a_binding_name_is_one_slot_and_its_identity_is_the_name() {
    let document = body(concat!(
        "<label data-bind-text=\"score\">0</label>",
        "<label data-bind-text=\"score\">0</label>",
        "<label data-bind-text=\"lives\">3</label>"
    ))
    .expect("the document compiles");

    let score = UiBindingId::from_name("score");
    let slot = document.binding_slot(score).expect("the slot is declared");
    assert_eq!(document.string(slot.name), "score");
    assert_eq!(document.binding_slots().len(), 2);
    assert_eq!(
        document.bindings_of(score).count(),
        2,
        "one write drives every element that binds the name"
    );
    let bound: Vec<_> = document
        .bindings_of(score)
        .map(|binding| binding.element)
        .collect();
    let labels = &document.element(document.root()).unwrap().children;
    assert_eq!(bound, labels[..2]);
    assert!(
        document
            .binding_slot(UiBindingId::from_name("absent"))
            .is_none(),
        "a name the document never bound names no slot"
    );
}

#[test]
fn each_expansion_binds_the_element_it_holds_through_one_slot() {
    let definition = "<ui-component name=\"row\">\
         <label data-bind-text=\"score\">0</label>\
         </ui-component>";
    let document = compile(&document(
        definition,
        "<ui-use component=\"row\"></ui-use><ui-use component=\"row\"></ui-use>",
    ))
    .expect("the document compiles");

    assert_eq!(document.binding_slots().len(), 1, "one authored name");
    assert_eq!(
        document
            .bindings_of(UiBindingId::from_name("score"))
            .count(),
        2,
        "each expansion binds the label it holds"
    );
}

#[test]
fn a_slot_carries_the_kind_its_target_and_element_decide() {
    for markup in [
        "<input data-bind-readonly='locked'>",
        "<textarea data-bind-readonly='locked'></textarea>",
        "<input data-bind-digits-only='digits'>",
        "<textarea data-bind-digits-only='digits'></textarea>",
    ] {
        assert_eq!(kind(markup), CompiledBindingKind::Boolean);
    }
    assert!(body("<button data-bind-readonly='locked'></button>").is_err());
    assert!(body("<button data-bind-digits-only='digits'></button>").is_err());
    assert_eq!(
        kind(r#"<label data-bind-text="a">0</label>"#),
        CompiledBindingKind::Text
    );
    assert_eq!(
        kind(r#"<div data-bind-class="a"></div>"#),
        CompiledBindingKind::Text
    );
    assert_eq!(
        kind(r#"<div data-bind-visible="a"></div>"#),
        CompiledBindingKind::Boolean
    );
    assert_eq!(
        kind(r#"<div data-bind-enabled="a"></div>"#),
        CompiledBindingKind::Boolean
    );
    assert_eq!(
        kind(r#"<input data-bind-value="a">"#),
        CompiledBindingKind::Text
    );
    assert_eq!(
        kind(r#"<slider data-bind-value="a"></slider>"#),
        CompiledBindingKind::Number,
        "one attribute, and the element decides what it carries"
    );
    assert_eq!(
        kind(r#"<toggle data-bind-checked="a"></toggle>"#),
        CompiledBindingKind::Boolean
    );
    assert_eq!(
        kind(r#"<img data-bind-image="a">"#),
        CompiledBindingKind::Asset
    );
    assert_eq!(
        kind(r#"<panel selection-mode="single" data-bind-selected-index="a"></panel>"#),
        CompiledBindingKind::Integer
    );
    assert_eq!(
        kind(r#"<panel selection-mode="single" data-bind-selected-key="a"></panel>"#),
        CompiledBindingKind::CollectionKey
    );
    assert_eq!(
        kind(r#"<panel selection-mode="multiple" data-bind-selected-keys="a"></panel>"#),
        CompiledBindingKind::CollectionKeys
    );
}

#[test]
fn an_element_with_nothing_to_drive_is_rejected() {
    let errors = body(concat!(
        "<div data-bind-checked=\"on\"></div>",
        "<div data-bind-image=\"pic\"></div>",
        "<button data-bind-value=\"amount\"></button>"
    ))
    .expect_err("none of these elements has the slot the author bound");

    assert_eq!(
        kinds(&errors),
        [
            UiCompileErrorKind::UnbindableTarget {
                attribute: "data-bind-checked".to_owned(),
                tag: "div".to_owned()
            },
            UiCompileErrorKind::UnbindableTarget {
                attribute: "data-bind-image".to_owned(),
                tag: "div".to_owned()
            },
            UiCompileErrorKind::UnbindableTarget {
                attribute: "data-bind-value".to_owned(),
                tag: "button".to_owned()
            },
        ]
    );
}

#[test]
fn a_selection_binding_needs_the_mode_it_drives() {
    let errors = body(concat!(
        "<panel data-bind-selected-key=\"pick\"></panel>",
        "<panel selection-mode=\"single\" data-bind-selected-keys=\"picks\"></panel>"
    ))
    .expect_err("neither element holds the selection its binding writes");

    assert_eq!(
        kinds(&errors),
        [
            UiCompileErrorKind::SelectionModeRequired {
                attribute: "data-bind-selected-key".to_owned(),
                mode: "single"
            },
            UiCompileErrorKind::SelectionModeRequired {
                attribute: "data-bind-selected-keys".to_owned(),
                mode: "multiple"
            },
        ]
    );
}

#[test]
fn one_binding_name_carries_one_kind() {
    let errors = body(concat!(
        "<label data-bind-text=\"score\">0</label>",
        "<toggle data-bind-checked=\"score\"></toggle>"
    ))
    .expect_err("one write cannot be text here and a boolean there");

    assert_eq!(
        kinds(&errors),
        [UiCompileErrorKind::ConflictingBindingKind {
            name: "score".to_owned(),
            carries: "text",
            bound: "boolean",
        }]
    );
}

#[test]
fn two_binding_names_that_derive_one_identity_are_rejected() {
    let errors = body(concat!(
        "<div data-bind-visible=\"glbvs\"></div>",
        "<div data-bind-visible=\"yacxa\"></div>"
    ))
    .expect_err("the two names derive the same slot identity");

    assert_eq!(
        kinds(&errors),
        [UiCompileErrorKind::BindingNameCollision {
            name: "yacxa".to_owned(),
            other: "glbvs".to_owned(),
        }],
        "merging them would drive elements no author bound together"
    );
}
