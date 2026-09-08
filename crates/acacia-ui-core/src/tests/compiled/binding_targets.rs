use super::*;
use crate::compiled::{CompiledItemBinding, CompiledItemSource, CompiledItemTemplate};

fn disclosure() -> CompiledUiDocumentParts {
    let (mut parts, named) = document_parts(&["foldout"]);
    let CompiledNodeKind::Element(element) = &mut parts.nodes[1].kind else {
        unreachable!()
    };
    element.tag = named[0];
    parts.binding_slots = bound_parts().binding_slots;
    parts.binding_slots[0].kind = CompiledBindingKind::Boolean;
    parts.bindings = vec![CompiledBinding {
        element: LABEL,
        target: CompiledBindingTarget::Expanded,
        slot: 0,
    }];
    parts
}

#[test]
fn expansion_binding_requires_a_disclosure_and_boolean_slot() {
    let parts = disclosure();
    let document = CompiledUiDocument::new(parts.clone()).unwrap();
    CompiledUiDocument::from_bytes(&document.to_bytes()).unwrap();
    let mut wrong_kind = parts.clone();
    wrong_kind.binding_slots[0].kind = CompiledBindingKind::Number;
    assert!(matches!(
        error(wrong_kind),
        CompiledUiDocumentError::InvalidBindingTarget { .. }
    ));
    let mut wrong_element = parts;
    wrong_element.bindings[0].element = BODY;
    assert!(matches!(
        error(wrong_element),
        CompiledUiDocumentError::InvalidBindingTarget { .. }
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
        target: CompiledBindingTarget::Expanded,
        source: CompiledItemSource::Key,
    });
    assert!(matches!(
        error(parts),
        CompiledUiDocumentError::InvalidBindingTarget { .. }
    ));
}
