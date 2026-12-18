use super::{capture, restore};
use crate::{
    MountedUIInstance, UIBindingValue, UICollectionChange, UICollectionId, UICollectionRecord, UISelectionKey,
};
use std::sync::Arc;

const MARKUP: &str = r#"<!DOCTYPE html><html><head><template name="row">
    <div id="row" acacia-item-key="$key" style="height: 20px">
        <label id="label" acacia-bind-text="$item.label"></label>
    </div>
    </template></head><body><div id="list" aria-multiselectable="true"
    acacia-items="rows" acacia-item-template="row"></div><input id="field" type="text" value="abcdef"></input>
    <menu id="menu" popover="auto"><button id="action">act</button></menu></body></html>"#;

fn mount(source: &str) -> MountedUIInstance {
    MountedUIInstance::new(
        Arc::new(crate::test_support::document(source)),
        Some("project://ui/test.html"),
    )
}

fn record(key: UISelectionKey, text: &str) -> UICollectionRecord {
    UICollectionRecord::new(
        key,
        vec![(
            crate::UICollectionFieldId::from_name("label"),
            UIBindingValue::text(text.into()),
        )],
    )
}

fn fill(state: &mut MountedUIInstance) {
    crate::replace_presentation_collection(
        state,
        UICollectionId::from_name("rows"),
        vec![
            record(UISelectionKey::Integer(0), "integer zero"),
            record(UISelectionKey::Text(String::new()), "empty text"),
        ],
    )
    .unwrap();
}

fn label(state: &MountedUIInstance, key: &UISelectionKey) -> crate::UIElementId {
    state
        .collection_item_handle(state.element_handle("list").unwrap(), key, "label")
        .unwrap()
}

#[test]
fn keyed_recycling_restores_full_typed_keys_and_compiled_template_identity() {
    let mut source = mount(MARKUP);
    fill(&mut source);
    let old = label(&source, &UISelectionKey::Integer(0));
    crate::apply_presentation_collection_diff(
        &mut source,
        UICollectionId::from_name("rows"),
        &[UICollectionChange::Remove {
            key: UISelectionKey::Integer(0),
        }],
    )
    .unwrap();
    crate::apply_presentation_collection_diff(
        &mut source,
        UICollectionId::from_name("rows"),
        &[UICollectionChange::Insert {
            after: Some(UISelectionKey::Text(String::new())),
            record: record(UISelectionKey::Integer(0), "recycled"),
        }],
    )
    .unwrap();
    assert_eq!(source.resolve(old), Err(crate::UIHandleRefusal::Stale));
    let current = label(&source, &UISelectionKey::Integer(0));
    source.write_text(current, "runtime label").unwrap();
    source.write_class(current, "selected-record", true).unwrap();
    source
        .write_custom_state(current, crate::intern_custom_state("snapshot-selected"), true)
        .unwrap();

    let mut target = mount(MARKUP);
    fill(&mut target);
    let previous = label(&target, &UISelectionKey::Integer(0));
    restore(&mut target, &capture(&source).unwrap()).unwrap();
    assert!(target.resolve(previous).is_err());
    let zero = label(&target, &UISelectionKey::Integer(0));
    let empty = label(&target, &UISelectionKey::Text(String::new()));
    assert_eq!(target.read_text(zero).unwrap().as_deref(), Some("runtime label"));
    assert_eq!(target.read_text(empty).unwrap().as_deref(), Some("empty text"));
    assert!(
        target
            .view()
            .classes(target.resolve(zero).unwrap())
            .iter()
            .any(|name| name == "selected-record")
    );
    assert!(crate::presentation_state(&target, zero, "snapshot-selected").unwrap());
    assert!(target.element_handle("label").is_none());
}

#[test]
fn asset_remount_restores_presentation_focus_popup_and_composition() {
    use acacia_ui_text::{TextComposition, TextFieldOp, TextFieldPolicy};
    let mut source = mount(MARKUP);
    let field_handle = source.element_handle("field").unwrap();
    let field = source.resolve(field_handle).unwrap();
    let menu = source.resolve(source.element_handle("menu").unwrap()).unwrap();
    source.focused_node = Some(field);
    source.focus_visible = true;
    source.focus_modality = crate::UIFocusModality::Keyboard;
    {
        let mut live = source.live_node_mut(field).unwrap();
        live.set_pseudo_state(crate::PseudoState::FOCUS);
        live.state_mut().scroll_offset = [3.0, 0.0];
    }
    source.open_popup_owned(
        menu,
        crate::UIPopupAnchor::Element(field),
        acacia_ui_api::UIPopupPlacement {
            side: acacia_ui_api::UIPopupSide::Bottom,
            alignment: acacia_ui_api::UIPopupAlignment::Start,
            offset: acacia_ui_api::UILengthPercentage::ZERO,
        },
        crate::UIPopupBehavior::menu(),
        None,
    );
    let mut live_field = source.live_node_mut(field).unwrap();
    let field_state = live_field.text_field_mut();
    field_state.apply(
        "abcdef",
        TextFieldPolicy::default(),
        TextFieldOp::Place {
            offset: 2,
            affinity: acacia_ui_text::TextAffinity::Downstream,
            extend: false,
        },
    );
    field_state.apply(
        "abcdef",
        TextFieldPolicy::default(),
        TextFieldOp::Compose(Some(&TextComposition::new("typed", Some((0, 5))))),
    );
    let mut target = mount("<!DOCTYPE html><html><body><span id=\"field\">old asset</span></body></html>");
    let old = target.element_handle("field").unwrap();
    restore(&mut target, &capture(&source).unwrap()).unwrap();
    assert!(target.resolve(old).is_err());
    assert_eq!(target.document.bytes(), source.document.bytes());
    let field = target.resolve(target.element_handle("field").unwrap()).unwrap();
    assert_eq!(target.focused_node, Some(field));
    assert_eq!(target.focus_modality, crate::UIFocusModality::Keyboard);
    assert_eq!(
        target.view().live_node(field).unwrap().state().scroll_offset,
        [3.0, 0.0]
    );
    assert_eq!(target.text_field(field).unwrap().selection().caret(), 2);
    assert_eq!(target.text_field(field).unwrap().preedit(), "typed");
    assert_eq!(target.popups.len(), 1);
    assert_eq!(
        target.popups.iter().next().unwrap().anchor,
        crate::UIPopupAnchor::Element(field)
    );
}

#[test]
fn malformed_snapshot_leaves_the_receiving_asset_and_state_unchanged() {
    let mut source = mount(MARKUP);
    fill(&mut source);
    let mut snapshot = super::capture::capture(&source).unwrap();
    let duplicate = snapshot.collections[0].1[0].clone();
    snapshot.collections[0].1.push(duplicate);
    let mut bytes = super::MAGIC.to_vec();
    bytes.extend(postcard::to_allocvec(&snapshot).unwrap());
    let mut target = mount("<!DOCTYPE html><html><body><label id=\"state\">retained</label></body></html>");
    let before = capture(&target).unwrap();
    assert!(restore(&mut target, &bytes).is_err());
    assert_eq!(capture(&target).unwrap(), before);
    let mut snapshot = super::capture::capture(&source).unwrap();
    snapshot.schema = super::SCHEMA + 1;
    let mut unsupported = super::MAGIC.to_vec();
    unsupported.extend(postcard::to_allocvec(&snapshot).unwrap());
    let error = restore(&mut target, &unsupported).unwrap_err();
    assert_eq!(error.to_string(), "unsupported UI snapshot schema or trailing data");
    assert_eq!(capture(&target).unwrap(), before);

    let mut trailing = before.clone();
    trailing.push(0);
    assert!(restore(&mut target, &trailing).is_err());
    assert_eq!(capture(&target).unwrap(), before);
}

#[test]
fn tree_expansion_and_typed_parent_keys_restore_before_projected_state() {
    let markup = r#"<!DOCTYPE html>
<html><head><template name="row"><div id="row" acacia-item-key="$key" style="height: 20px">
        <label id="label" acacia-bind-text="$item.label"></label></div></template></head><body>
        <acacia-tree-view id="list" acacia-items="rows"
            acacia-item-template="row" acacia-overscan="2"></acacia-tree-view>
        </body></html>"#;
    let mut source = mount(markup);
    crate::replace_presentation_collection(
        &mut source,
        UICollectionId::from_name("rows"),
        vec![
            record(UISelectionKey::Integer(0), "parent"),
            record(UISelectionKey::Text(String::new()), "child").with_parent(UISelectionKey::Integer(0)),
        ],
    )
    .unwrap();
    let view = source.element_handle("list").unwrap();
    crate::set_presentation_tree_expanded(&mut source, view, &UISelectionKey::Integer(0), true).unwrap();
    let child = label(&source, &UISelectionKey::Text(String::new()));
    source.write_text(child, "expanded child").unwrap();
    let child_node = source.resolve(child).unwrap();
    assert!(source.live_node_mut(child_node).unwrap().write_class("dimmed", true));
    let mut target = mount(markup);
    restore(&mut target, &capture(&source).unwrap()).unwrap();
    assert_eq!(
        target.collections.projection(0).unwrap().expanded,
        vec![UISelectionKey::Integer(0)]
    );
    let child = label(&target, &UISelectionKey::Text(String::new()));
    assert_eq!(target.read_text(child).unwrap().as_deref(), Some("expanded child"));
    assert_eq!(
        target.classes_at(target.resolve(child).unwrap()),
        source.classes_at(child_node)
    );
    assert_eq!(
        target.collection_records(UICollectionId::from_name("rows")).unwrap()[1].parent,
        Some(UISelectionKey::Integer(0))
    );
}

#[test]
fn a_dialog_the_document_wrote_open_and_closed_restores_closed() {
    use acacia_ui_style::selector::DomAccess;

    const OPEN_DIALOG: &str = r#"<!DOCTYPE html><html><body><dialog id="written" open></dialog></body></html>"#;
    let mut source = mount(OPEN_DIALOG);
    let dialog = source.resolve(source.element_handle("written").unwrap()).unwrap();
    source.open_popup(
        dialog,
        crate::UIPopupAnchor::Point([0.0, 0.0]),
        acacia_ui_api::UIPopupPlacement {
            side: acacia_ui_api::UIPopupSide::Bottom,
            alignment: acacia_ui_api::UIPopupAlignment::Start,
            offset: acacia_ui_api::UILengthPercentage::ZERO,
        },
        crate::UIPopupBehavior::menu(),
    );
    assert!(source.close_popup(dialog));

    let mut target = mount(OPEN_DIALOG);
    let written = target.resolve(target.element_handle("written").unwrap()).unwrap();
    assert_eq!(
        target.view().value(written, "open"),
        Some(""),
        "the document wrote it open"
    );
    restore(&mut target, &capture(&source).unwrap()).unwrap();
    let written = target.resolve(target.element_handle("written").unwrap()).unwrap();
    assert_eq!(target.view().value(written, "open"), None);
    assert!(!target.view().is_open(written));
    assert!(!target.popups.is_open(written));
}
