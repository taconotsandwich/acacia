use acacia_ui_api::{UICollectionFieldId, UICollectionId, UICommandError};
use acacia_ui_layout::DirtyFlags;
use std::sync::Arc;

use crate::{
    MountedUIInstance, UIBindingValue, UICollectionChange, UICollectionRecord, UIHandleRefusal, UISelectionKey,
    apply_presentation_collection_diff, presentation_collection, replace_presentation_collection,
};

const MARKUP: &str = r#"<!DOCTYPE html><html><head><template name="row">
    <div id="row" acacia-item-key="$key" class="authored">
        <label id="label" acacia-bind-text="$item.label">placeholder</label>
        <input id="field" type="text" acacia-bind-value="$item.label"></input>
        <input id="toggle" type="checkbox" acacia-bind-checked="$item.checked">
        <span id="position" acacia-bind-text="$index"></span>
    </div></template></head><body>
    <div id="list" aria-multiselectable="true" acacia-items="rows" acacia-item-template="row"></div>
    </body></html>"#;

fn collection() -> UICollectionId {
    UICollectionId::from_name("rows")
}
fn key(value: i64) -> UISelectionKey {
    UISelectionKey::Integer(value)
}
fn record(value: i64, label: &str) -> UICollectionRecord {
    UICollectionRecord::new(
        key(value),
        vec![
            (
                UICollectionFieldId::from_name("label"),
                UIBindingValue::text(label.into()),
            ),
            (
                UICollectionFieldId::from_name("checked"),
                UIBindingValue::boolean(false),
            ),
        ],
    )
}
fn mount() -> MountedUIInstance {
    MountedUIInstance::new(Arc::new(crate::test_support::document(MARKUP)), None)
}
fn item(state: &MountedUIInstance, value: i64, local_id: &str) -> acacia_ui_api::UIElementId {
    state
        .collection_item_handle(state.element_handle("list").unwrap(), &key(value), local_id)
        .unwrap()
}

#[test]
fn local_selectors_use_live_state_inside_their_own_projected_record() {
    let mut state = mount();
    replace_presentation_collection(&mut state, collection(), vec![record(1, "first"), record(2, "second")]).unwrap();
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
    let list = state.resolve(state.element_handle("list").unwrap()).unwrap();
    assert_eq!(state.find_local_selector(list, "#field"), None);
    assert_eq!(state.find_local_selector(field, "label["), None);
}

#[test]
fn collection_bindings_write_both_text_slots_without_mutating_the_document() {
    let mut state = mount();
    let authored_nodes = crate::test_support::fixture_dom(&state.document).nodes.len();
    assert_eq!(
        replace_presentation_collection(&mut state, collection(), vec![record(1, "first")]),
        Ok(true)
    );
    for local_id in ["label", "field"] {
        assert_eq!(state.read_text(item(&state, 1, local_id)), Ok(Some("first".into())));
    }
    let field = state.resolve(item(&state, 1, "field")).unwrap();
    assert!(state.text_slot_of(field).is_some());
    assert_eq!(
        crate::test_support::fixture_dom(&state.document).nodes.len(),
        authored_nodes
    );
    assert!(state.element_handle("label").is_none());
    assert_eq!(state.read_text(item(&state, 1, "position")), Ok(Some("0".into())));
}

#[test]
fn collection_reorder_keeps_keyed_handles_focus_selection_and_local_edits() {
    let mut state = mount();
    replace_presentation_collection(&mut state, collection(), vec![record(1, "first"), record(2, "second")]).unwrap();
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
        &[UICollectionChange::Move {
            key: key(1),
            after: Some(key(2)),
        }],
    )
    .unwrap();
    assert_eq!(item(&state, 1, "field"), field);
    assert_eq!(state.focused_node, Some(node));
    assert_eq!(state.read_text(field), Ok(Some("local edit".into())));
    assert_eq!(state.nodes[node as usize].scroll_offset, [0.0, 7.0]);
    assert_eq!(crate::presentation_selected_keys(&state, list), Ok(vec![key(1)]));
    assert_eq!(state.read_text(item(&state, 1, "position")), Ok(Some("1".into())));
    apply_presentation_collection_diff(
        &mut state,
        collection(),
        &[UICollectionChange::Update {
            key: key(1),
            fields: vec![(
                UICollectionFieldId::from_name("label"),
                UIBindingValue::text("server edit".into()),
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
    assert_eq!(state.resolve(old), Err(UIHandleRefusal::Stale));
    assert_eq!(state.identify(old_node), acacia_ui_api::UIElementId::NONE);
    assert_eq!(state.focused_node, None);
    assert!(!state.view().is_displayed(old_node));
    replace_presentation_collection(&mut state, collection(), vec![record(2, "new")]).unwrap();
    let new = item(&state, 2, "field");
    assert_eq!(state.resolve(new), Ok(old_node));
    assert_ne!(new, old);
    assert_eq!(state.nodes.len(), node_count);
    assert_eq!(state.resolve(old), Err(UIHandleRefusal::Stale));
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
    unknown
        .fields
        .push((UICollectionFieldId::from_name("absent"), UIBindingValue::boolean(true)));
    let mut wrong = record(2, "second");
    wrong.fields[0].1 = UIBindingValue::number(f64::NAN);
    for records in [
        vec![record(2, "a"), record(2, "b")],
        vec![duplicate],
        vec![missing],
        vec![unknown],
        vec![wrong],
    ] {
        assert!(replace_presentation_collection(&mut state, collection(), records).is_err());
        assert_eq!(presentation_collection(&state, collection()), Ok(original.clone()));
        assert_eq!(state.nodes.len(), count);
        assert_eq!(state.read_text(label), Ok(Some("first".into())));
        assert!(state.nodes.iter().all(|node| node.dirty.is_empty()));
    }
    assert_eq!(
        apply_presentation_collection_diff(
            &mut state,
            collection(),
            &[
                UICollectionChange::Remove { key: key(1) },
                UICollectionChange::Move {
                    key: key(1),
                    after: None
                },
            ]
        ),
        Err(UICommandError::TransactionRejected)
    );
    assert_eq!(
        apply_presentation_collection_diff(
            &mut state,
            collection(),
            &[UICollectionChange::Update {
                key: key(1),
                fields: vec![
                    (
                        UICollectionFieldId::from_name("label"),
                        UIBindingValue::text("a".into())
                    ),
                    (
                        UICollectionFieldId::from_name("label"),
                        UIBindingValue::text("b".into())
                    )
                ]
            },]
        ),
        Err(UICommandError::TransactionRejected)
    );
    assert_eq!(presentation_collection(&state, collection()), Ok(original));
    assert!(state.nodes.iter().all(|node| node.dirty.is_empty()));
}

#[test]
fn two_mounts_and_two_views_keep_separate_projection_identities() {
    let document = Arc::new(crate::test_support::document(&MARKUP.replace(
        "</body>",
        "<div id=\"second\" acacia-items=\"rows\" acacia-item-template=\"row\"></div></body>",
    )));
    let mut first = MountedUIInstance::new(Arc::clone(&document), None);
    let second = MountedUIInstance::new(document, None);
    replace_presentation_collection(&mut first, collection(), vec![record(1, "first")]).unwrap();
    let a = item(&first, 1, "label");
    let b = first
        .collection_item_handle(first.element_handle("second").unwrap(), &key(1), "label")
        .unwrap();
    assert_ne!(a, b);
    assert_eq!(first.read_text(b), Ok(Some("first".into())));
    assert_eq!(presentation_collection(&second, collection()), Ok(vec![]));
    assert_eq!(second.resolve(a), Err(UIHandleRefusal::ForeignInstance));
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
    assert_eq!(state.read_text(item(&state, ROWS - 1, "label")), Ok(Some("row".into())));
    records.remove(0);
    replace_presentation_collection(&mut state, collection(), records.clone()).unwrap();
    assert_eq!(state.resolve(first), Err(UIHandleRefusal::Stale));
    records.push(record(ROWS, "again"));
    replace_presentation_collection(&mut state, collection(), records).unwrap();
    assert_eq!(state.resolve(first), Err(UIHandleRefusal::Stale));
    let again = item(&state, ROWS, "label");
    assert_eq!(state.resolve(again), Ok(node));
    assert_eq!(state.read_text(again), Ok(Some("again".into())));
}

#[test]
fn releasing_item_with_hovered_tooltip_invoker_or_popup_clears_tooltip_hover() {
    let html = r#"<!DOCTYPE html><html><head>
    <template name="inv_row"><button id="inv_btn" acacia-item-key="$key" interestfor="doc_tip"></button></template>
    <template name="tip_row"><div id="tip_box" acacia-item-key="$key" popover="hint">Hint</div></template>
    </head><body>
    <button id="doc_btn" interestfor="tip_box"></button>
    <div id="doc_tip" popover="hint">DocHint</div>
    <div id="inv_list" acacia-items="inv_rows" acacia-item-template="inv_row"></div>
    <div id="tip_list" acacia-items="tip_rows" acacia-item-template="tip_row"></div>
    </body></html>"#;
    let mut state = MountedUIInstance::new(Arc::new(crate::test_support::document(html)), None);
    let inv_collection = UICollectionId::from_name("inv_rows");
    let tip_collection = UICollectionId::from_name("tip_rows");
    let doc_tip = state.find_authored_node("doc_tip").unwrap();
    let doc_btn = state.find_authored_node("doc_btn").unwrap();
    let inv_list = state.element_handle("inv_list").unwrap();
    let tip_list = state.element_handle("tip_list").unwrap();

    replace_presentation_collection(
        &mut state,
        inv_collection,
        vec![UICollectionRecord::new(key(1), Vec::new())],
    )
    .unwrap();
    let inv_btn = state
        .resolve(state.collection_item_handle(inv_list, &key(1), "inv_btn").unwrap())
        .unwrap();
    state.tooltip_hover = Some(crate::popup::TooltipHover {
        invoker: inv_btn,
        tooltip: doc_tip,
        since: 0.0,
        left_since: None,
        dismissed: false,
    });
    replace_presentation_collection(&mut state, inv_collection, Vec::new()).unwrap();
    assert!(state.tooltip_hover.is_none(), "releasing hovered invoker clears hover");

    replace_presentation_collection(
        &mut state,
        tip_collection,
        vec![UICollectionRecord::new(key(2), Vec::new())],
    )
    .unwrap();
    let tip_box = state
        .resolve(state.collection_item_handle(tip_list, &key(2), "tip_box").unwrap())
        .unwrap();
    state.tooltip_hover = Some(crate::popup::TooltipHover {
        invoker: doc_btn,
        tooltip: tip_box,
        since: 0.0,
        left_since: None,
        dismissed: false,
    });
    replace_presentation_collection(&mut state, tip_collection, Vec::new()).unwrap();
    assert!(state.tooltip_hover.is_none(), "releasing hovered tooltip clears hover");
}

#[test]
fn collection_focus_step_moves_between_list_view_rows() {
    let html = r#"<!DOCTYPE html><html><head>
    <template name="item"><button id="btn" acacia-item-key="$key"></button></template>
    </head><body>
    <acacia-list-view id="rows" acacia-items="rows" acacia-item-template="item"></acacia-list-view>
    </body></html>"#;
    let mut state = MountedUIInstance::new(Arc::new(crate::test_support::document(html)), None);
    let collection_id = UICollectionId::from_name("rows");
    replace_presentation_collection(
        &mut state,
        collection_id,
        vec![
            UICollectionRecord::new(key(1), Vec::new()),
            UICollectionRecord::new(key(2), Vec::new()),
        ],
    )
    .unwrap();
    let list_handle = state.element_handle("rows").unwrap();
    let row1 = state
        .resolve(state.collection_item_handle(list_handle, &key(1), "btn").unwrap())
        .unwrap();
    let row2 = state
        .resolve(state.collection_item_handle(list_handle, &key(2), "btn").unwrap())
        .unwrap();
    state.focused_node = Some(row1);
    assert_eq!(
        crate::systems::focus::order::collection_focus_step(&mut state, acacia_ui_api::UIFocusDirection::Down),
        Some(Some(row2))
    );
    assert_eq!(
        crate::systems::focus::order::collection_focus_step(&mut state, acacia_ui_api::UIFocusDirection::Right),
        None
    );
}

/// A listener that counts its own release.
struct Released(Arc<std::sync::atomic::AtomicUsize>);

impl acacia_ui_api::UIListenerCallback for Released {
    fn call(
        &self,
        _: &mut acacia_ecs::World,
        _: acacia_ui_api::UIListenerCall<'_>,
        _: &mut acacia_ui_api::UIDispatchOutcome,
    ) {
    }

    fn owner(&self) -> acacia_ui_api::UIListenerHostKind {
        acacia_ui_api::UIListenerHostKind::Engine
    }
}

impl Drop for Released {
    fn drop(&mut self) {
        self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }
}

#[test]
fn a_row_leaving_the_collection_releases_its_listeners_and_a_kept_row_keeps_them() {
    let mut state = mount();
    replace_presentation_collection(&mut state, collection(), vec![record(1, "first"), record(2, "second")]).unwrap();
    let listen = |state: &mut MountedUIInstance, element| {
        let released = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let options = acacia_ui_api::UIListenerOptions {
            capture: false.into(),
            passive: true.into(),
            once: false.into(),
        };
        let listener = state
            .add_event_listener(
                element,
                acacia_ui_api::UIEventId::Click,
                acacia_ui_api::UIEventPhase::End,
                options,
                Arc::new(Released(Arc::clone(&released))),
            )
            .unwrap();
        (listener, released)
    };
    let released = |count: &Arc<std::sync::atomic::AtomicUsize>| count.load(std::sync::atomic::Ordering::SeqCst);
    let (first_row, second_row) = (item(&state, 1, "row"), item(&state, 2, "row"));
    let (_, first) = listen(&mut state, first_row);
    let (kept_listener, kept) = listen(&mut state, second_row);
    let first_field = item(&state, 1, "field");
    let (_, field) = listen(&mut state, first_field);

    // Row 1 is parked in the pool.
    replace_presentation_collection(&mut state, collection(), vec![record(2, "second")]).unwrap();
    assert_eq!((released(&first), released(&field), released(&kept)), (1, 1, 0));
    assert!(
        state.remove_event_listener(second_row, kept_listener),
        "the kept row keeps its listener"
    );

    // Row 2 is rebound in place to the record that replaces it.
    let (_, rebound) = listen(&mut state, second_row);
    replace_presentation_collection(&mut state, collection(), vec![record(3, "third")]).unwrap();
    assert_eq!(released(&rebound), 1);
    assert_eq!(state.resolve(second_row), Err(UIHandleRefusal::Stale));
    assert_eq!(
        (released(&first), released(&field)),
        (1, 1),
        "nothing is released twice"
    );
}
