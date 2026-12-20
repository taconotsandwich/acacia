use super::*;
use crate::compiled::{CompiledItemBinding, CompiledItemSource, CompiledItemTemplate};

fn disclosure() -> CompiledUIDocumentParts {
    let (mut parts, named) = document_parts(&["details"]);
    let CompiledNodeKind::Element(element) = &mut parts.nodes[1].kind else {
        unreachable!()
    };
    element.tag = named[0];
    parts.binding_slots = bound_parts().binding_slots;
    parts.binding_slots[0].kind = CompiledBindingKind::Boolean;
    parts.bindings = vec![CompiledBinding {
        element: LABEL,
        target: CompiledBindingTarget::Property(UIPropertyId::EXPANDED),
        slot: 0,
        inverted: false,
    }];
    parts
}

#[test]
fn expansion_binding_requires_a_disclosure_and_boolean_slot() {
    let parts = disclosure();
    let document = CompiledUIDocument::new(parts.clone()).unwrap();
    CompiledUIDocument::from_bytes(&document.to_bytes()).unwrap();
    let mut wrong_kind = parts.clone();
    wrong_kind.binding_slots[0].kind = CompiledBindingKind::Number;
    assert!(matches!(
        error(wrong_kind),
        CompiledUIDocumentError::InvalidBindingTarget { .. }
    ));
    let mut wrong_element = parts;
    wrong_element.bindings[0].element = BODY;
    assert!(matches!(
        error(wrong_element),
        CompiledUIDocumentError::InvalidBindingTarget { .. }
    ));
}

#[test]
fn projected_expansion_rejects_a_key_as_a_boolean_source() {
    let mut parts = disclosure();
    parts.bindings.clear();
    let CompiledNodeKind::Element(root) = &mut parts.nodes[0].kind else {
        unreachable!()
    };
    root.children.clear();
    parts.nodes[1].parent = None;
    parts.item_templates.push(CompiledItemTemplate {
        name: parts.local_ids[0].name,
        root: LABEL,
    });
    parts.item_bindings.push(CompiledItemBinding {
        template: 0,
        element: LABEL,
        target: CompiledBindingTarget::Property(UIPropertyId::EXPANDED),
        source: CompiledItemSource::Key,
        inverted: false,
    });
    assert!(matches!(
        error(parts),
        CompiledUIDocumentError::InvalidBindingTarget { .. }
    ));
}

#[test]
fn a_surface_offers_what_its_tag_and_input_type_hold() {
    use crate::compiled::CompiledBindingSurface;
    use CompiledBindingKind::{Number, Text};

    let surface = |tag, input_type| CompiledBindingSurface {
        tag,
        input_type,
        selection_mode: acacia_ui_api::UISelectionMode::None,
    };
    assert_eq!(surface("path", None).kind_of(UIPropertyId::PATH_DATA), Some(Text));
    assert_eq!(surface("svg", None).kind_of(UIPropertyId::PATH_DATA), None);
    assert_eq!(surface("div", None).kind_of(UIPropertyId::PATH_DATA), None);
    assert_eq!(surface("input", None).kind_of(UIPropertyId::VALUE), Some(Text));
    assert_eq!(surface("input", Some("text")).kind_of(UIPropertyId::VALUE), Some(Text));
    assert_eq!(
        surface("input", Some("Range")).kind_of(UIPropertyId::VALUE),
        Some(Number)
    );
    assert_eq!(surface("input", Some("Checkbox")).kind_of(UIPropertyId::VALUE), None);
    assert_eq!(surface("textarea", None).kind_of(UIPropertyId::VALUE), Some(Text));
    assert_eq!(surface("input", Some("date")).kind_of(UIPropertyId::VALUE), Some(Text));
    for input_type in ["number", "Range", "date", "month", "week", "time", "datetime-local"] {
        assert_eq!(
            surface("input", Some(input_type)).kind_of(UIPropertyId::VALUE_AS_NUMBER),
            Some(Number),
            "{input_type}"
        );
    }
    for (tag, input_type) in [("input", None), ("input", Some("color")), ("progress", None)] {
        assert_eq!(
            surface(tag, input_type).kind_of(UIPropertyId::VALUE_AS_NUMBER),
            None,
            "{tag} {input_type:?}"
        );
    }
}

#[test]
fn a_binding_attribute_names_the_property_it_binds_and_nothing_else_does() {
    use crate::compiled::{binding_attribute, bound_property};

    for property in [
        UIPropertyId::TEXT,
        UIPropertyId::CHECKED,
        UIPropertyId::EXPANDED,
        UIPropertyId::VALUE_AS_NUMBER,
    ] {
        let attribute = binding_attribute(property).expect("the property is bindable");
        assert_eq!(bound_property(attribute), Some(property), "{attribute}");
    }
    assert_eq!(
        binding_attribute(UIPropertyId::VALUE_AS_NUMBER),
        Some("acacia-bind-value-as-number")
    );
    assert_eq!(bound_property("data-score"), None);
    assert_eq!(bound_property(""), None);
}

#[test]
fn custom_property_binding_validates_declaration_index_kind_and_uniqueness() {
    let mut parts = bound_parts();
    parts.binding_slots[0].kind = CompiledBindingKind::Number;
    let CompiledNodeKind::Element(element) = &mut parts.nodes[1].kind else {
        unreachable!()
    };
    element.inline_style = acacia_ui_style::parse_inline_style("height: 20px; --depth: 0");
    parts.bindings = vec![CompiledBinding {
        element: LABEL,
        target: CompiledBindingTarget::CustomProperty { declaration: 1 },
        slot: 0,
        inverted: false,
    }];

    let document = CompiledUIDocument::new(parts.clone()).unwrap();
    let decoded = CompiledUIDocument::from_bytes(&document.to_bytes()).unwrap();
    assert_eq!(decoded, document);

    // Out-of-bounds declaration index is refused.
    let mut oob = parts.clone();
    oob.bindings[0].target = CompiledBindingTarget::CustomProperty { declaration: 9 };
    assert!(matches!(
        error(oob),
        CompiledUIDocumentError::InvalidBindingTarget { .. }
    ));

    // Ordinary CSS longhand declaration is refused.
    let mut non_custom = parts.clone();
    non_custom.bindings[0].target = CompiledBindingTarget::CustomProperty { declaration: 0 };
    assert!(matches!(
        error(non_custom),
        CompiledUIDocumentError::InvalidBindingTarget { .. }
    ));

    // Non-Number slot kind is refused.
    let mut wrong_kind = parts.clone();
    wrong_kind.binding_slots[0].kind = CompiledBindingKind::Text;
    assert!(matches!(
        error(wrong_kind),
        CompiledUIDocumentError::InvalidBindingTarget { .. }
    ));

    // Inverted custom property binding is refused.
    let mut inverted = parts.clone();
    inverted.bindings[0].inverted = true;
    assert!(matches!(
        error(inverted),
        CompiledUIDocumentError::InvalidBindingTarget { .. }
    ));

    // Duplicate custom property declarations in inline_style are refused.
    let mut dup_decl = parts.clone();
    if let CompiledNodeKind::Element(el) = &mut dup_decl.nodes[1].kind {
        el.inline_style = acacia_ui_style::parse_inline_style("--depth: 0; --depth: 1");
    }
    dup_decl.bindings[0].target = CompiledBindingTarget::CustomProperty { declaration: 0 };
    assert!(matches!(
        error(dup_decl),
        CompiledUIDocumentError::InvalidBindingTarget { .. }
    ));

    // Duplicate bindings targeting the same declaration are refused.
    let mut dup_binding = parts;
    dup_binding.bindings.push(dup_binding.bindings[0]);
    assert!(matches!(
        error(dup_binding),
        CompiledUIDocumentError::InvalidBindingTarget { .. }
    ));
}

#[test]
fn binding_inverts_matches_only_negated_boolean_attributes() {
    use crate::compiled::binding_inverts;

    assert!(binding_inverts("acacia-bind-disabled"));
    assert!(!binding_inverts("acacia-bind-hidden"));
    assert!(!binding_inverts("acacia-bind-value"));
    assert!(!binding_inverts("acacia-bind-text"));
    assert!(!binding_inverts(""));
}

#[test]
fn read_only_and_input_mode_require_text_input_surfaces() {
    use crate::compiled::CompiledBindingSurface;
    use CompiledBindingKind::{Boolean, Text};

    let surface = |tag, input_type| CompiledBindingSurface {
        tag,
        input_type,
        selection_mode: acacia_ui_api::UISelectionMode::None,
    };
    assert_eq!(
        surface("textarea", None).kind_of(UIPropertyId::READ_ONLY),
        Some(Boolean)
    );
    assert_eq!(surface("textarea", None).kind_of(UIPropertyId::INPUT_MODE), Some(Text));
    assert_eq!(surface("input", None).kind_of(UIPropertyId::READ_ONLY), Some(Boolean));
    assert_eq!(
        surface("input", Some("email")).kind_of(UIPropertyId::INPUT_MODE),
        Some(Text)
    );
    assert_eq!(
        surface("input", Some("checkbox")).kind_of(UIPropertyId::READ_ONLY),
        None
    );
    assert_eq!(surface("input", Some("Range")).kind_of(UIPropertyId::INPUT_MODE), None);
    assert_eq!(surface("div", None).kind_of(UIPropertyId::READ_ONLY), None);
    assert_eq!(surface("div", None).kind_of(UIPropertyId::INPUT_MODE), None);
}

#[test]
fn projected_custom_properties_reject_only_duplicate_declarations_on_an_element() {
    use crate::compiled::CompiledCollectionField;
    use acacia_ui_api::UICollectionFieldId;

    let (mut parts, named) = document_parts(&["rows", "value"]);
    let CompiledNodeKind::Element(root) = &mut parts.nodes[0].kind else {
        unreachable!()
    };
    root.children.clear();
    parts.nodes[1].parent = None;
    let CompiledNodeKind::Element(item) = &mut parts.nodes[1].kind else {
        unreachable!()
    };
    item.inline_style = acacia_ui_style::parse_inline_style("--alpha: 1; --beta: 2");
    parts.item_templates.push(CompiledItemTemplate {
        name: named[0],
        root: LABEL,
    });
    let field_id = UICollectionFieldId::from_name("value");
    parts.collection_fields.push(CompiledCollectionField {
        id: field_id,
        name: named[1],
        kind: CompiledBindingKind::Number,
    });
    parts.item_bindings = vec![
        CompiledItemBinding {
            template: 0,
            element: LABEL,
            target: CompiledBindingTarget::CustomProperty { declaration: 0 },
            source: CompiledItemSource::Field(field_id),
            inverted: false,
        },
        CompiledItemBinding {
            template: 0,
            element: LABEL,
            target: CompiledBindingTarget::CustomProperty { declaration: 1 },
            source: CompiledItemSource::Field(field_id),
            inverted: false,
        },
    ];

    CompiledUIDocument::new(parts.clone()).expect("distinct custom properties in one item element are valid");

    let mut duplicate = parts;
    duplicate.item_bindings.push(duplicate.item_bindings[0]);
    assert!(matches!(
        error(duplicate),
        CompiledUIDocumentError::InvalidBindingTarget { .. }
    ));
}

#[test]
fn non_text_property_binding_does_not_require_a_text_slot_while_text_does() {
    let mut enabled_on_body = bound_parts();
    enabled_on_body.binding_slots[0].kind = CompiledBindingKind::Boolean;
    enabled_on_body.bindings = vec![CompiledBinding {
        element: BODY,
        target: CompiledBindingTarget::Property(UIPropertyId::ENABLED),
        slot: 0,
        inverted: false,
    }];
    CompiledUIDocument::new(enabled_on_body)
        .expect("a non-text property binding does not require a text slot on its element");

    let mut text_on_body = bound_parts();
    text_on_body.bindings[0].element = BODY;
    assert!(matches!(
        error(text_on_body),
        CompiledUIDocumentError::InvalidBindingTarget { .. }
    ));
}
