//! Bindings: what an element offers, and the named slot a consumer writes.

use acacia_ui_api::{UiBindingId, UiPropertyId};
use acacia_ui_core::compiled::{CompiledBindingKind, CompiledBindingTarget, CompiledUIDocument};

use super::{compile, document, kinds};
use crate::diagnostic::{UICompileErrorKind, UICompileErrors};

/// The document `markup` is the body of.
fn body(markup: &str) -> Result<CompiledUIDocument, UICompileErrors> {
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
        kind(r#"<input type="number" acacia-bind-value="quantity">"#),
        CompiledBindingKind::Number
    );
    assert_eq!(
        kind(r#"<textarea acacia-bind-value="message"></textarea>"#),
        CompiledBindingKind::Text
    );
}

#[test]
fn a_text_binding_needs_an_unambiguous_slot() {
    let document = body(r#"<label acacia-bind-text="score">0</label>"#).expect("a text slot binding compiles");
    let binding = document.bindings()[0];
    assert_eq!(binding.target, CompiledBindingTarget::Property(UiPropertyId::TEXT));
    let slot = document.binding_slot_of(&binding).expect("the binding names a slot");
    assert_eq!(document.string(slot.name), "score");

    let errors =
        body(r#"<p acacia-bind-text="score">a<span>b</span></p>"#).expect_err("mixed content has no writable slot");
    assert_eq!(
        kinds(&errors),
        [UICompileErrorKind::TextSlotRequired {
            attribute: "acacia-bind-text".to_owned(),
            tag: "p".to_owned()
        }]
    );
}

#[test]
fn binding_names_must_name_exactly_one_thing() {
    let errors = body(concat!(
        "<input acacia-bind-value=\"\">",
        "<input acacia-bind-value=\"two names\">"
    ))
    .expect_err("both bindings are unusable");

    assert_eq!(
        kinds(&errors),
        [
            UICompileErrorKind::EmptyBindingName {
                attribute: "acacia-bind-value".to_owned()
            },
            UICompileErrorKind::InvalidBindingName {
                attribute: "acacia-bind-value".to_owned(),
                value: "two names".to_owned()
            },
        ]
    );
}

#[test]
fn binding_attributes_leave_the_attribute_table() {
    let document = body(r#"<input name="hp" acacia-bind-value="health">"#).expect("the input compiles");
    let body_node = document.element(document.root()).unwrap().children[0];
    let input = document.element(body_node).unwrap().children[0];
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
        "<label acacia-bind-text=\"score\">0</label>",
        "<label acacia-bind-text=\"score\">0</label>",
        "<label acacia-bind-text=\"lives\">3</label>"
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
    let bound: Vec<_> = document.bindings_of(score).map(|binding| binding.element).collect();
    let body_node = document.element(document.root()).unwrap().children[0];
    let labels = &document.element(body_node).unwrap().children;
    assert_eq!(bound, labels[..2]);
    assert!(
        document.binding_slot(UiBindingId::from_name("absent")).is_none(),
        "a name the document never bound names no slot"
    );
}

#[test]
fn each_expansion_binds_the_element_it_holds_through_one_slot() {
    let definition = "<acacia-component name=\"x-row\">\
         <label acacia-bind-text=\"score\">0</label>\
         </acacia-component>";
    let document = compile(&document(definition, "<x-row></x-row><x-row></x-row>")).expect("the document compiles");

    assert_eq!(document.binding_slots().len(), 1, "one authored name");
    assert_eq!(
        document.bindings_of(UiBindingId::from_name("score")).count(),
        2,
        "each expansion binds the label it holds"
    );
}

#[test]
fn a_slot_carries_the_kind_its_target_and_element_decide() {
    for markup in [
        "<input acacia-bind-readonly='locked'>",
        "<textarea acacia-bind-readonly='locked'></textarea>",
    ] {
        assert_eq!(kind(markup), CompiledBindingKind::Boolean);
    }
    for markup in [
        "<input acacia-bind-inputmode='digits'>",
        "<textarea acacia-bind-inputmode='digits'></textarea>",
    ] {
        assert_eq!(kind(markup), CompiledBindingKind::Text);
    }
    assert!(body("<button acacia-bind-readonly='locked'></button>").is_err());
    assert!(body("<button acacia-bind-inputmode='digits'></button>").is_err());
    assert_eq!(
        kind(r#"<label acacia-bind-text="a">0</label>"#),
        CompiledBindingKind::Text
    );
    assert_eq!(kind(r#"<div acacia-bind-class="a"></div>"#), CompiledBindingKind::Text);
    assert_eq!(
        kind(r#"<div acacia-bind-hidden="!a"></div>"#),
        CompiledBindingKind::Boolean
    );
    assert_eq!(
        kind(r#"<div acacia-bind-disabled="!a"></div>"#),
        CompiledBindingKind::Boolean
    );
    assert_eq!(kind(r#"<input acacia-bind-value="a">"#), CompiledBindingKind::Text);
    assert_eq!(
        kind(r#"<input type="range" acacia-bind-value="a">"#),
        CompiledBindingKind::Number,
        "one attribute, and the element decides what it carries"
    );
    assert_eq!(
        kind(r#"<input type="checkbox" acacia-bind-checked="a">"#),
        CompiledBindingKind::Boolean
    );
    assert_eq!(kind(r#"<img acacia-bind-src="a">"#), CompiledBindingKind::Asset);
    assert_eq!(
        kind(r#"<acacia-list-view aria-multiselectable="false" acacia-bind-selected-index="a"></acacia-list-view>"#),
        CompiledBindingKind::Integer
    );
    assert_eq!(
        kind(r#"<acacia-list-view aria-multiselectable="false" acacia-bind-selected-key="a"></acacia-list-view>"#),
        CompiledBindingKind::CollectionKey
    );
    assert_eq!(
        kind(r#"<acacia-list-view aria-multiselectable="true" acacia-bind-selected-keys="a"></acacia-list-view>"#),
        CompiledBindingKind::CollectionKeys
    );
}

#[test]
fn an_element_with_nothing_to_drive_is_rejected() {
    let errors = body(concat!(
        "<div acacia-bind-checked=\"on\"></div>",
        "<div acacia-bind-src=\"pic\"></div>",
        "<button acacia-bind-value=\"amount\"></button>"
    ))
    .expect_err("none of these elements has the slot the author bound");

    assert_eq!(
        kinds(&errors),
        [
            UICompileErrorKind::UnbindableTarget {
                attribute: "acacia-bind-checked".to_owned(),
                tag: "div".to_owned()
            },
            UICompileErrorKind::UnbindableTarget {
                attribute: "acacia-bind-src".to_owned(),
                tag: "div".to_owned()
            },
            UICompileErrorKind::UnbindableTarget {
                attribute: "acacia-bind-value".to_owned(),
                tag: "button".to_owned()
            },
        ]
    );
}

#[test]
fn a_selection_binding_needs_the_mode_it_drives() {
    let errors = body(concat!(
        "<div acacia-bind-selected-key=\"pick\"></div>",
        "<acacia-list-view aria-multiselectable=\"false\" acacia-bind-selected-keys=\"picks\"></acacia-list-view>"
    ))
    .expect_err("neither element holds the selection its binding writes");

    assert_eq!(
        kinds(&errors),
        [
            UICompileErrorKind::SelectionModeRequired {
                attribute: "acacia-bind-selected-key".to_owned(),
                mode: "false"
            },
            UICompileErrorKind::SelectionModeRequired {
                attribute: "acacia-bind-selected-keys".to_owned(),
                mode: "true"
            },
        ]
    );
}

#[test]
fn one_binding_name_carries_one_kind() {
    let errors = body(concat!(
        "<label acacia-bind-text=\"score\">0</label>",
        "<input type=\"checkbox\" acacia-bind-checked=\"score\">"
    ))
    .expect_err("one write cannot be text here and a boolean there");

    assert_eq!(
        kinds(&errors),
        [UICompileErrorKind::ConflictingBindingKind {
            name: "score".to_owned(),
            carries: "text",
            bound: "boolean",
        }]
    );
}

#[test]
fn two_binding_names_that_derive_one_identity_are_rejected() {
    let errors = body(concat!(
        "<div acacia-bind-hidden=\"!glbvs\"></div>",
        "<div acacia-bind-hidden=\"!yacxa\"></div>"
    ))
    .expect_err("the two names derive the same slot identity");

    assert_eq!(
        kinds(&errors),
        [UICompileErrorKind::BindingNameCollision {
            name: "yacxa".to_owned(),
            other: "glbvs".to_owned(),
        }],
        "merging them would drive elements no author bound together"
    );
}

#[test]
fn leading_bang_and_disabled_hidden_bindings_record_inversion_only_on_booleans() {
    let compiled = compile(&document(
        "<template name=\"row\"><div acacia-item-key=\"$key\">\
         <button acacia-bind-disabled=\"$item.locked\"></button>\
         <span acacia-bind-hidden=\"!$item.shown\"></span>\
         </div></template>",
        "<button acacia-bind-disabled=\"!ready\"></button>\
         <button acacia-bind-disabled=\"busy\"></button>\
         <div acacia-bind-hidden=\"!visible\"></div>\
         <div acacia-bind-hidden=\"hid\"></div>\
         <input type=\"checkbox\" acacia-bind-checked=\"!off\">\
         <div acacia-items=\"rows\" acacia-item-template=\"row\"></div>",
    ))
    .unwrap();
    let inverted: Vec<bool> = compiled.bindings().iter().map(|b| b.inverted).collect();
    assert_eq!(inverted, [false, true, false, true, true]);
    let item_inverted: Vec<bool> = compiled.item_bindings().iter().map(|b| b.inverted).collect();
    assert_eq!(item_inverted, [true, false]);

    // Leading `!` on non-Boolean, double `!`, bare `!`, or `! x` are rejected.
    for bad in [
        r#"<label acacia-bind-text="!score">0</label>"#,
        r#"<div acacia-bind-hidden="!!shown"></div>"#,
        r#"<div acacia-bind-hidden="!"></div>"#,
        r#"<div acacia-bind-hidden="! shown"></div>"#,
    ] {
        assert!(body(bad).is_err(), "{bad}");
    }

    // Legacy `data-bind-visible` is author data, not an engine binding. // legacy-rejected-in-test
    let legacy = body(r#"<div data-bind-visible="shown"></div>"#).unwrap(); // legacy-rejected-in-test
    assert!(legacy.bindings().is_empty());
}

#[test]
fn style_bindings_compile_for_slots_and_templates() {
    let compiled = compile(&document(
        "<template name=\"row\">\
         <div acacia-item-key=\"$key\" style=\"height: 20px; --depth: 0; --weight: 1 !important\" \
              acacia-bind-style=\"--depth: $item.depth; --weight: $item.weight;\"></div>\
         </template>",
        "<div style=\"--bar-height: 0\" acacia-bind-style=\"--bar-height: height\"></div>\
         <div acacia-items=\"rows\" acacia-item-template=\"row\"></div>",
    ))
    .expect("valid style bindings compile");

    assert_eq!(compiled.bindings().len(), 1);
    let slot_binding = compiled.bindings()[0];
    assert_eq!(
        slot_binding.target,
        CompiledBindingTarget::CustomProperty { declaration: 0 }
    );
    assert!(!slot_binding.inverted);
    let slot = compiled.binding_slot_of(&slot_binding).unwrap();
    assert_eq!(compiled.string(slot.name), "height");
    assert_eq!(slot.kind, CompiledBindingKind::Number);

    assert_eq!(compiled.item_bindings().len(), 2);
    assert_eq!(
        compiled.item_bindings()[0].target,
        CompiledBindingTarget::CustomProperty { declaration: 1 }
    );
    assert_eq!(
        compiled.item_bindings()[1].target,
        CompiledBindingTarget::CustomProperty { declaration: 2 }
    );
    assert!(
        compiled
            .collection_fields()
            .iter()
            .all(|f| f.kind == CompiledBindingKind::Number)
    );
}

#[test]
fn style_bindings_reject_every_invalid_form() {
    let cases = [
        // Missing target / no style attribute / case mismatch
        r#"<div acacia-bind-style="--depth: depth"></div>"#,
        r#"<div style="height: 20px" acacia-bind-style="--depth: depth"></div>"#,
        r#"<div style="--Depth: 0" acacia-bind-style="--depth: depth"></div>"#,
        // Ordinary CSS property as target
        r#"<div style="height: 20px" acacia-bind-style="height: height"></div>"#,
        // Duplicate target in acacia-bind-style
        r#"<div style="--depth: 0" acacia-bind-style="--depth: a; --depth: b"></div>"#,
        // Duplicate declaration in style attribute
        r#"<div style="--depth: 0; --depth: 1" acacia-bind-style="--depth: a"></div>"#,
        // Inversion
        r#"<div style="--depth: 0" acacia-bind-style="--depth: !flag"></div>"#,
        // Literals and expressions
        r#"<div style="--depth: 0" acacia-bind-style="--depth: 12"></div>"#,
        r#"<div style="--depth: 0" acacia-bind-style="--depth: 12px"></div>"#,
        r#"<div style="--depth: 0" acacia-bind-style="--depth: true"></div>"#,
        r#"<div style="--depth: 0" acacia-bind-style="--depth: 'abc'"></div>"#,
        r#"<div style="--depth: 0" acacia-bind-style="--depth: a + b"></div>"#,
        r#"<div style="--depth: 0" acacia-bind-style="--depth: calc(1px)"></div>"#,
        // Empty / malformed entries
        r#"<div style="--depth: 0" acacia-bind-style=""></div>"#,
        r#"<div style="--depth: 0" acacia-bind-style=";"></div>"#,
        r#"<div style="--depth: 0" acacia-bind-style="--depth"></div>"#,
        r#"<div style="--depth: 0" acacia-bind-style="--depth: a;; --depth: b"></div>"#,
        r#"<div style="--depth: 0" acacia-bind-style="--: a"></div>"#,
        // Item reference outside template
        r#"<div style="--depth: 0" acacia-bind-style="--depth: $item.depth"></div>"#,
        r#"<div style="--depth: 0" acacia-bind-style="--depth: $key"></div>"#,
        r#"<div style="--depth: 0" acacia-bind-style="--depth: $index"></div>"#,
    ];
    for bad in cases {
        let errors = body(bad).expect_err(&format!("expected compile error for: {bad}"));
        assert!(
            errors
                .errors()
                .iter()
                .any(|e| matches!(e.kind, UICompileErrorKind::InvalidStyleBinding { .. })),
            "expected InvalidStyleBinding for {bad}, got {:?}",
            kinds(&errors)
        );
    }

    // Template rejections: $key, $index, inversion, expressions, plain slot name.
    let template_cases = [
        r#"<div acacia-item-key="$key" style="--d: 0" acacia-bind-style="--d: $key"></div>"#,
        r#"<div acacia-item-key="$key" style="--d: 0" acacia-bind-style="--d: $index"></div>"#,
        r#"<div acacia-item-key="$key" style="--d: 0" acacia-bind-style="--d: !$item.depth"></div>"#,
        r#"<div acacia-item-key="$key" style="--d: 0" acacia-bind-style="--d: $item.depth * 2"></div>"#,
        r#"<div acacia-item-key="$key" style="--d: 0" acacia-bind-style="--d: 5"></div>"#,
        r#"<div acacia-item-key="$key" style="--d: 0" acacia-bind-style="--d: depth"></div>"#,
    ];
    for tpl in template_cases {
        let doc = document(
            &format!("<template name=\"row\">{tpl}</template>"),
            "<div acacia-items=\"rows\" acacia-item-template=\"row\"></div>",
        );
        let errors = compile(&doc).expect_err(&format!("expected template compile error for: {tpl}"));
        assert!(
            errors
                .errors()
                .iter()
                .any(|e| matches!(e.kind, UICompileErrorKind::InvalidStyleBinding { .. })),
            "expected InvalidStyleBinding for {tpl}, got {:?}",
            kinds(&errors)
        );
    }

    // Kind conflicts: slot bound to text + style binding, and item field bound to text + style binding.
    let slot_conflict =
        body(r#"<label acacia-bind-text="shared">0</label><div style="--d: 0" acacia-bind-style="--d: shared"></div>"#)
            .expect_err("slot kind conflict must fail");
    assert!(
        slot_conflict
            .errors()
            .iter()
            .any(|e| matches!(e.kind, UICompileErrorKind::ConflictingBindingKind { .. }))
    );

    let field_conflict = compile(&document(
        "<template name=\"row\">\
         <div acacia-item-key=\"$key\" style=\"--d: 0\" acacia-bind-style=\"--d: $item.shared\">\
         <label acacia-bind-text=\"$item.shared\"></label></div>\
         </template>",
        "<div acacia-items=\"rows\" acacia-item-template=\"row\"></div>",
    ))
    .expect_err("item field kind conflict must fail");
    assert!(
        field_conflict
            .errors()
            .iter()
            .any(|e| matches!(e.kind, UICompileErrorKind::ConflictingItemFieldKind { .. }))
    );
}

#[test]
fn style_bindings_distinguish_undeclared_and_duplicate_custom_properties() {
    let missing = body(r#"<div style="height: 20px" acacia-bind-style="--depth: depth"></div>"#)
        .expect_err("undeclared custom property must fail");
    assert_eq!(
        kinds(&missing),
        [UICompileErrorKind::InvalidStyleBinding {
            value: "--depth: depth".to_owned(),
            reason: "'--depth' is not declared in this element's style attribute".to_owned(),
        }]
    );

    let duplicate = body(r#"<div style="--depth: 0; --depth: 1" acacia-bind-style="--depth: a"></div>"#)
        .expect_err("duplicate custom property must fail");
    assert_eq!(
        kinds(&duplicate),
        [UICompileErrorKind::InvalidStyleBinding {
            value: "--depth: a".to_owned(),
            reason: "'--depth' is declared more than once in this element's style attribute".to_owned(),
        }]
    );
}
