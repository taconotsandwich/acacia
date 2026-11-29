use std::sync::Arc;

use acacia_ui_api::{UiCollectionFieldId, UiCollectionId, UiCommandError};
use acacia_ui_layout::DirtyFlags;

use crate::{
    MountedUiInstance, UiBindingValue, UiCollectionChange, UiCollectionRecord, UiHandleRefusal,
    UiSelectionKey, apply_presentation_collection_diff, presentation_collection,
    replace_presentation_collection,
};

const MARKUP: &str = r#"<html><head><ui-template name="row">
    <div id="row" data-item-key="$key" class="authored">
        <label id="label" data-bind-text="$item.label">placeholder</label>
        <input id="field" type="text" data-bind-value="$item.label"></input>
        <toggle id="toggle" data-bind-checked="$item.checked"></toggle>
        <span id="position" data-bind-text="$index"></span>
    </div></ui-template></head><body>
    <div id="list" selection-mode="multiple" data-items="rows" data-item-template="row"></div>
    </body></html>"#;

fn collection() -> UiCollectionId {
    UiCollectionId::from_name("rows")
}
fn key(value: i64) -> UiSelectionKey {
    UiSelectionKey::Integer(value)
}
fn record(value: i64, label: &str) -> UiCollectionRecord {
    UiCollectionRecord::new(
        key(value),
        vec![
            (
                UiCollectionFieldId::from_name("label"),
                UiBindingValue::Text(label.into()),
            ),
            (
                UiCollectionFieldId::from_name("checked"),
                UiBindingValue::Boolean(false),
            ),
        ],
    )
}
fn mount() -> MountedUiInstance {
    MountedUiInstance::new(Arc::new(crate::test_support::document(MARKUP)), None)
}
fn item(state: &MountedUiInstance, value: i64, local_id: &str) -> acacia_ui_api::UiElementId {
    state
        .collection_item_handle(state.element_handle("list").unwrap(), &key(value), local_id)
        .unwrap()
}

#[test]
fn local_selectors_use_live_state_inside_their_own_projected_record() {
    let mut state = mount();
    replace_presentation_collection(
        &mut state,
        collection(),
        vec![record(1, "first"), record(2, "second")],
    )
    .unwrap();
    let row = item(&state, 2, "row");
    let field = state.resolve(item(&state, 2, "field")).unwrap();
    let label = state.resolve(item(&state, 2, "label")).unwrap();
    state.write_class(row, "editing", true).unwrap();
    assert_eq!(
        state.find_local_selector(field, ":scope.editing > label + input"),
        Some(field)
    );
    assert_eq!(state.find_local_selector(field, "#label"), Some(label));
    assert_eq!(state.find_local_selector(field, "#list"), None);
    let list = state
        .resolve(state.element_handle("list").unwrap())
        .unwrap();
    assert_eq!(state.find_local_selector(list, "#field"), None);
    assert_eq!(state.find_local_selector(field, "label["), None);
}

#[test]
fn collection_bindings_write_both_text_slots_without_mutating_the_document() {
    let mut state = mount();
    let authored_nodes = crate::test_support::fixture_dom(&state.document)
        .nodes
        .len();
    assert_eq!(
        replace_presentation_collection(&mut state, collection(), vec![record(1, "first")]),
        Ok(true)
    );
    for local_id in ["label", "field"] {
        assert_eq!(
            state.read_text(item(&state, 1, local_id)),
            Ok(Some("first".into()))
        );
    }
    let field = state.resolve(item(&state, 1, "field")).unwrap();
    assert!(state.text_slot_of(field).is_some());
    assert_eq!(
        crate::test_support::fixture_dom(&state.document)
            .nodes
            .len(),
        authored_nodes
    );
    assert!(state.element_handle("label").is_none());
    assert_eq!(
        state.read_text(item(&state, 1, "position")),
        Ok(Some("0".into()))
    );
}

#[test]
fn collection_reorder_keeps_keyed_handles_focus_selection_and_local_edits() {
    let mut state = mount();
    replace_presentation_collection(
        &mut state,
        collection(),
        vec![record(1, "first"), record(2, "second")],
    )
    .unwrap();
    let field = item(&state, 1, "field");
    let node = state.resolve(field).unwrap();
    state.focused_node = Some(node);
    state.write_text(field, "local edit").unwrap();
    state.nodes[node as usize].scroll_offset = [0.0, 7.0];
    let list = state.element_handle("list").unwrap();
    crate::set_presentation_selected_keys(&mut state, list, &[key(1)]).unwrap();
    let selected_row = state.resolve(item(&state, 1, "row")).unwrap();
    let other_row = state.resolve(item(&state, 2, "row")).unwrap();
    assert!(state.view().is_selected(selected_row));
    assert!(!state.view().is_selected(other_row));
    apply_presentation_collection_diff(
        &mut state,
        collection(),
        &[UiCollectionChange::Move {
            key: key(1),
            after: Some(key(2)),
        }],
    )
    .unwrap();
    assert_eq!(item(&state, 1, "field"), field);
    assert_eq!(state.focused_node, Some(node));
    assert_eq!(state.read_text(field), Ok(Some("local edit".into())));
    assert_eq!(state.nodes[node as usize].scroll_offset, [0.0, 7.0]);
    assert_eq!(
        crate::presentation_selected_keys(&state, list),
        Ok(vec![key(1)])
    );
    assert_eq!(
        state.read_text(item(&state, 1, "position")),
        Ok(Some("1".into()))
    );
    apply_presentation_collection_diff(
        &mut state,
        collection(),
        &[UiCollectionChange::Update {
            key: key(1),
            fields: vec![(
                UiCollectionFieldId::from_name("label"),
                UiBindingValue::Text("server edit".into()),
            )],
        }],
    )
    .unwrap();
    assert_eq!(state.read_text(field), Ok(Some("server edit".into())));
}

#[test]
fn collection_recycling_invalidates_handles_and_resets_all_row_presentation() {
    let mut state = mount();
    replace_presentation_collection(&mut state, collection(), vec![record(1, "first")]).unwrap();
    let old = item(&state, 1, "field");
    let old_node = state.resolve(old).unwrap();
    let row = item(&state, 1, "row");
    state.write_class(row, "edited", true).unwrap();
    state
        .write_custom_state(row, acacia_ui_style::intern_custom_state("expanded"), true)
        .unwrap();
    state.focused_node = Some(old_node);
    state.nodes[old_node as usize].scroll_offset = [2.0, 8.0];
    state.text_fields.insert(old_node, Default::default());
    let node_count = state.nodes.len();
    replace_presentation_collection(&mut state, collection(), vec![]).unwrap();
    assert_eq!(state.resolve(old), Err(UiHandleRefusal::Stale));
    assert_eq!(state.identify(old_node), acacia_ui_api::UiElementId::NONE);
    assert_eq!(state.focused_node, None);
    assert!(!state.view().is_displayed(old_node));
    replace_presentation_collection(&mut state, collection(), vec![record(2, "new")]).unwrap();
    let new = item(&state, 2, "field");
    assert_eq!(state.resolve(new), Ok(old_node));
    assert_ne!(new, old);
    assert_eq!(state.nodes.len(), node_count);
    assert_eq!(state.resolve(old), Err(UiHandleRefusal::Stale));
    assert_eq!(state.nodes[old_node as usize].scroll_offset, [0.0, 0.0]);
    assert!(!state.text_fields.contains_key(&old_node));
    let row = state.resolve(item(&state, 2, "row")).unwrap();
    assert_eq!(state.classes_at(row), &["authored"]);
    assert!(state.custom_states_at(row).is_empty());
    assert_eq!(state.read_text(new), Ok(Some("new".into())));
}

#[test]
fn invalid_collection_batches_leave_records_topology_and_damage_unchanged() {
    let mut state = mount();
    let original = vec![record(1, "first")];
    replace_presentation_collection(&mut state, collection(), original.clone()).unwrap();
    let label = item(&state, 1, "label");
    let count = state.nodes.len();
    for node in &mut state.nodes {
        node.dirty = DirtyFlags::empty();
    }
    let mut duplicate = record(2, "second");
    duplicate.fields.push(duplicate.fields[0].clone());
    let mut missing = record(2, "second");
    missing.fields.pop();
    let mut unknown = record(2, "second");
    unknown.fields.push((
        UiCollectionFieldId::from_name("absent"),
        UiBindingValue::Boolean(true),
    ));
    let mut wrong = record(2, "second");
    wrong.fields[0].1 = UiBindingValue::Number(f64::NAN);
    for records in [
        vec![record(2, "a"), record(2, "b")],
        vec![duplicate],
        vec![missing],
        vec![unknown],
        vec![wrong],
    ] {
        assert!(replace_presentation_collection(&mut state, collection(), records).is_err());
        assert_eq!(
            presentation_collection(&state, collection()),
            Ok(original.clone())
        );
        assert_eq!(state.nodes.len(), count);
        assert_eq!(state.read_text(label), Ok(Some("first".into())));
        assert!(state.nodes.iter().all(|node| node.dirty.is_empty()));
    }
    assert_eq!(
        apply_presentation_collection_diff(
            &mut state,
            collection(),
            &[
                UiCollectionChange::Remove { key: key(1) },
                UiCollectionChange::Move {
                    key: key(1),
                    after: None
                },
            ]
        ),
        Err(UiCommandError::TransactionRejected)
    );
    assert_eq!(
        apply_presentation_collection_diff(
            &mut state,
            collection(),
            &[UiCollectionChange::Update {
                key: key(1),
                fields: vec![
                    (
                        UiCollectionFieldId::from_name("label"),
                        UiBindingValue::Text("a".into())
                    ),
                    (
                        UiCollectionFieldId::from_name("label"),
                        UiBindingValue::Text("b".into())
                    )
                ]
            },]
        ),
        Err(UiCommandError::TransactionRejected)
    );
    assert_eq!(presentation_collection(&state, collection()), Ok(original));
    assert!(state.nodes.iter().all(|node| node.dirty.is_empty()));
}

#[test]
fn two_mounts_and_two_views_keep_separate_projection_identities() {
    let document = Arc::new(crate::test_support::document(&MARKUP.replace(
        "</body>",
        "<div id=\"second\" data-items=\"rows\" data-item-template=\"row\"></div></body>",
    )));
    let mut first = MountedUiInstance::new(Arc::clone(&document), None);
    let second = MountedUiInstance::new(document, None);
    replace_presentation_collection(&mut first, collection(), vec![record(1, "first")]).unwrap();
    let a = item(&first, 1, "label");
    let b = first
        .collection_item_handle(first.element_handle("second").unwrap(), &key(1), "label")
        .unwrap();
    assert_ne!(a, b);
    assert_eq!(first.read_text(b), Ok(Some("first".into())));
    assert_eq!(presentation_collection(&second, collection()), Ok(vec![]));
    assert_eq!(second.resolve(a), Err(UiHandleRefusal::ForeignInstance));
}

#[test]
fn growing_a_collection_row_by_row_keeps_its_slot_ranges_few() {
    const ROWS: i64 = 64;
    let mut state = mount();
    let mut records = vec![record(0, "first")];
    replace_presentation_collection(&mut state, collection(), records.clone()).unwrap();
    let first = item(&state, 0, "label");
    let node = state.resolve(first).unwrap();
    for value in 1..ROWS {
        records.push(record(value, "row"));
        replace_presentation_collection(&mut state, collection(), records.clone()).unwrap();
    }
    // Other mounts take slots meanwhile, so a row may still need a range of
    // its own, but each such range is at least as large as all before it.
    let ranges = state.slot_ranges().count();
    assert!(
        ranges <= 2 + ROWS.ilog2() as usize,
        "{ranges} slot ranges for {ROWS} rows"
    );
    assert_eq!(state.resolve(first), Ok(node));
    assert_eq!(
        state.read_text(item(&state, ROWS - 1, "label")),
        Ok(Some("row".into()))
    );
    records.remove(0);
    replace_presentation_collection(&mut state, collection(), records.clone()).unwrap();
    assert_eq!(state.resolve(first), Err(UiHandleRefusal::Stale));
    records.push(record(ROWS, "again"));
    replace_presentation_collection(&mut state, collection(), records).unwrap();
    assert_eq!(state.resolve(first), Err(UiHandleRefusal::Stale));
    let again = item(&state, ROWS, "label");
    assert_eq!(state.resolve(again), Ok(node));
    assert_eq!(state.read_text(again), Ok(Some("again".into())));
}
