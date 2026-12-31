use std::sync::Arc;

use acacia_core::Entity;
use acacia_ecs::World;

use super::{capture, restore};
use crate::components::{UIControlState, UILayoutState};
use crate::ecs_dom::UIWorldViews;
use crate::{
    MountedUIInstance, UIBindingValue, UICollectionChange, UICollectionId, UICollectionRecord, UISelectionKey,
};

const MARKUP: &str = r#"<!DOCTYPE html><html><head><template name="row">
    <div id="row" acacia-item-key="$key" style="height: 20px">
        <label id="label" acacia-bind-text="$item.label"></label>
    </div>
    </template></head><body><div id="list" aria-multiselectable="true"
    acacia-items="rows" acacia-item-template="row"></div><input id="field" type="text" value="abcdef"></input>
    <menu id="menu" popover="auto"><button id="action">act</button></menu></body></html>"#;

fn mount(source: &str) -> (World, MountedUIInstance) {
    let mut world = World::new();
    let canvas = world.spawn();
    let state = MountedUIInstance::mount(
        &mut world,
        canvas,
        Arc::new(crate::test_support::document(source)),
        Some("project://ui/test.html"),
    );
    (world, state)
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

fn fill(world: &mut World, state: &mut MountedUIInstance) {
    crate::replace_presentation_collection(
        world,
        state,
        UICollectionId::from_name("rows"),
        vec![
            record(UISelectionKey::Integer(0), "integer zero"),
            record(UISelectionKey::Text(String::new()), "empty text"),
        ],
    )
    .unwrap();
}

fn label(world: &World, state: &MountedUIInstance, key: &UISelectionKey) -> Entity {
    state
        .collection_item_handle(world, state.element_handle(world, "list").unwrap(), key, "label")
        .unwrap()
}

#[test]
fn keyed_recycling_restores_full_typed_keys_and_compiled_template_identity() {
    let (mut source_world, mut source) = mount(MARKUP);
    fill(&mut source_world, &mut source);
    let old = label(&source_world, &source, &UISelectionKey::Integer(0));
    crate::apply_presentation_collection_diff(
        &mut source_world,
        &mut source,
        UICollectionId::from_name("rows"),
        &[UICollectionChange::Remove {
            key: UISelectionKey::Integer(0),
        }],
    )
    .unwrap();
    crate::apply_presentation_collection_diff(
        &mut source_world,
        &mut source,
        UICollectionId::from_name("rows"),
        &[UICollectionChange::Insert {
            after: Some(UISelectionKey::Text(String::new())),
            record: record(UISelectionKey::Integer(0), "recycled"),
        }],
    )
    .unwrap();
    assert_eq!(source.resolve(&source_world, old), Err(crate::UIHandleRefusal::Stale));
    let current = label(&source_world, &source, &UISelectionKey::Integer(0));
    source.write_text(&mut source_world, current, "runtime label").unwrap();
    source
        .write_class(&mut source_world, current, "selected-record", true)
        .unwrap();
    source
        .write_custom_state(
            &mut source_world,
            current,
            crate::intern_custom_state("snapshot-selected"),
            true,
        )
        .unwrap();

    let (mut target_world, mut target) = mount(MARKUP);
    fill(&mut target_world, &mut target);
    let previous = label(&target_world, &target, &UISelectionKey::Integer(0));
    restore(
        &mut target_world,
        &mut target,
        &capture(&source_world, &source).unwrap(),
    )
    .unwrap();
    assert!(target.resolve(&target_world, previous).is_err());
    let zero = label(&target_world, &target, &UISelectionKey::Integer(0));
    let empty = label(&target_world, &target, &UISelectionKey::Text(String::new()));
    assert_eq!(
        target.read_text(&target_world, zero).unwrap().as_deref(),
        Some("runtime label")
    );
    assert_eq!(
        target.read_text(&target_world, empty).unwrap().as_deref(),
        Some("empty text")
    );
    let zero_node = target.resolve(&target_world, zero).unwrap();
    assert!(
        target
            .classes_at(&target_world, zero_node)
            .iter()
            .any(|name| name == "selected-record")
    );
    assert!(crate::presentation_state(&target_world, &target, zero, "snapshot-selected").unwrap());
    assert!(target.element_handle(&target_world, "label").is_none());
}

#[test]
fn asset_remount_restores_presentation_focus_popup_and_composition() {
    use acacia_text::{TextComposition, TextFieldOp, TextFieldPolicy, TextFieldState};
    let (mut source_world, mut source) = mount(MARKUP);
    let field_handle = source.element_handle(&source_world, "field").unwrap();
    let field = source.resolve(&source_world, field_handle).unwrap();
    let menu_handle = source.element_handle(&source_world, "menu").unwrap();
    let menu = source.resolve(&source_world, menu_handle).unwrap();
    source.focused_node = Some(field);
    source.focus_visible = true;
    source.focus_modality = crate::UIFocusModality::Keyboard;
    source.set_pseudo_state(&mut source_world, field, crate::PseudoState::FOCUS);
    source_world
        .get_component_mut::<UILayoutState>(field)
        .unwrap()
        .set_scroll_offset([3.0, 0.0]);
    source.open_popup_owned(
        &mut source_world,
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
    {
        let mut control = source_world.get_component_mut::<UIControlState>(field).unwrap();
        let field_state = control.text_field.get_or_insert_with(TextFieldState::default);
        field_state.apply(
            "abcdef",
            TextFieldPolicy::default(),
            TextFieldOp::Place {
                offset: 2,
                affinity: acacia_text::TextAffinity::Downstream,
                extend: false,
            },
        );
        field_state.apply(
            "abcdef",
            TextFieldPolicy::default(),
            TextFieldOp::Compose(Some(&TextComposition::new("typed", Some((0, 5))))),
        );
    }
    let (mut target_world, mut target) =
        mount("<!DOCTYPE html><html><body><span id=\"field\">old asset</span></body></html>");
    let old = target.element_handle(&target_world, "field").unwrap();
    restore(
        &mut target_world,
        &mut target,
        &capture(&source_world, &source).unwrap(),
    )
    .unwrap();
    assert!(target.resolve(&target_world, old).is_err());
    assert_eq!(target.ui_document(), source.ui_document());
    let field = target
        .resolve(&target_world, target.element_handle(&target_world, "field").unwrap())
        .unwrap();
    assert_eq!(target.focused_node, Some(field));
    assert_eq!(target.focus_modality, crate::UIFocusModality::Keyboard);
    assert_eq!(
        target_world.get::<UILayoutState>(field).unwrap().scroll_offset(),
        [3.0, 0.0]
    );
    assert_eq!(target.text_field(&target_world, field).unwrap().selection().caret(), 2);
    assert_eq!(target.text_field(&target_world, field).unwrap().preedit(), "typed");
    assert_eq!(target.popups.len(), 1);
    assert_eq!(
        target.popups.iter().next().unwrap().anchor,
        crate::UIPopupAnchor::Element(field)
    );
}

#[test]
fn malformed_snapshot_leaves_the_receiving_asset_and_state_unchanged() {
    let (mut source_world, mut source) = mount(MARKUP);
    fill(&mut source_world, &mut source);
    let mut snapshot = super::capture::capture(&source_world, &source).unwrap();
    let duplicate = snapshot.collections[0].1[0].clone();
    snapshot.collections[0].1.push(duplicate);
    let mut bytes = super::MAGIC.to_vec();
    bytes.extend(postcard::to_allocvec(&snapshot).unwrap());
    let (mut target_world, mut target) =
        mount("<!DOCTYPE html><html><body><label id=\"state\">retained</label></body></html>");
    let before = capture(&target_world, &target).unwrap();
    assert!(restore(&mut target_world, &mut target, &bytes).is_err());
    assert_eq!(capture(&target_world, &target).unwrap(), before);
    let mut snapshot = super::capture::capture(&source_world, &source).unwrap();
    snapshot.schema = super::SCHEMA + 1;
    let mut unsupported = super::MAGIC.to_vec();
    unsupported.extend(postcard::to_allocvec(&snapshot).unwrap());
    let error = restore(&mut target_world, &mut target, &unsupported).unwrap_err();
    assert_eq!(error.to_string(), "unsupported UI snapshot schema or trailing data");
    assert_eq!(capture(&target_world, &target).unwrap(), before);

    let mut trailing = before.clone();
    trailing.push(0);
    assert!(restore(&mut target_world, &mut target, &trailing).is_err());
    assert_eq!(capture(&target_world, &target).unwrap(), before);
}

#[test]
fn tree_expansion_and_typed_parent_keys_restore_before_projected_state() {
    let markup = r#"<!DOCTYPE html>
<html><head><template name="row"><div id="row" acacia-item-key="$key" style="height: 20px">
        <label id="label" acacia-bind-text="$item.label"></label></div></template></head><body>
        <acacia-tree-view id="list" acacia-items="rows"
            acacia-item-template="row" acacia-overscan="2"></acacia-tree-view>
        </body></html>"#;
    let (mut source_world, mut source) = mount(markup);
    crate::replace_presentation_collection(
        &mut source_world,
        &mut source,
        UICollectionId::from_name("rows"),
        vec![
            record(UISelectionKey::Integer(0), "parent"),
            record(UISelectionKey::Text(String::new()), "child").with_parent(UISelectionKey::Integer(0)),
        ],
    )
    .unwrap();
    let view = source.element_handle(&source_world, "list").unwrap();
    crate::set_presentation_tree_expanded(&mut source_world, &mut source, view, &UISelectionKey::Integer(0), true)
        .unwrap();
    let child = label(&source_world, &source, &UISelectionKey::Text(String::new()));
    source.write_text(&mut source_world, child, "expanded child").unwrap();
    let child_node = source.resolve(&source_world, child).unwrap();
    assert!(source.write_class_slot(&mut source_world, child_node, "dimmed", true));
    let (mut target_world, mut target) = mount(markup);
    restore(
        &mut target_world,
        &mut target,
        &capture(&source_world, &source).unwrap(),
    )
    .unwrap();
    assert_eq!(
        target.collections.projection(0).unwrap().expanded,
        vec![UISelectionKey::Integer(0)]
    );
    let child = label(&target_world, &target, &UISelectionKey::Text(String::new()));
    assert_eq!(
        target.read_text(&target_world, child).unwrap().as_deref(),
        Some("expanded child")
    );
    assert_eq!(
        target.classes_at(&target_world, target.resolve(&target_world, child).unwrap()),
        source.classes_at(&source_world, child_node)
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
    let (mut source_world, mut source) = mount(OPEN_DIALOG);
    let dialog = source
        .resolve(&source_world, source.element_handle(&source_world, "written").unwrap())
        .unwrap();
    source.open_popup(
        &mut source_world,
        dialog,
        crate::UIPopupAnchor::Point([0.0, 0.0]),
        acacia_ui_api::UIPopupPlacement {
            side: acacia_ui_api::UIPopupSide::Bottom,
            alignment: acacia_ui_api::UIPopupAlignment::Start,
            offset: acacia_ui_api::UILengthPercentage::ZERO,
        },
        crate::UIPopupBehavior::menu(),
    );
    assert!(source.close_popup(&mut source_world, dialog));

    let (mut target_world, mut target) = mount(OPEN_DIALOG);
    let written = target
        .resolve(&target_world, target.element_handle(&target_world, "written").unwrap())
        .unwrap();
    {
        let views = UIWorldViews::new(&target_world);
        assert_eq!(
            views.tree(&target).value(written, "open"),
            Some(""),
            "the document wrote it open"
        );
    }
    restore(
        &mut target_world,
        &mut target,
        &capture(&source_world, &source).unwrap(),
    )
    .unwrap();
    let written = target
        .resolve(&target_world, target.element_handle(&target_world, "written").unwrap())
        .unwrap();
    let views = UIWorldViews::new(&target_world);
    let tree = views.tree(&target);
    assert_eq!(tree.value(written, "open"), None);
    assert!(!tree.is_open(written));
    assert!(!target.popups.is_open(written));
}
