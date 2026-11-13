use super::{UiDocumentStore, input_canvas, tap_key, ui_layout_system, ui_style_resolution_system};
use crate::{MountedUiInstance, UiCollectionRecord, UiSelectionKey};

#[test]
fn tree_pointer_invocation_expands_and_collapses_the_same_record() {
    let (mut world, entity) = input_canvas(MARKUP, 300, 300);
    fill(
        world
            .resource_mut::<UiDocumentStore>()
            .get_mut(entity)
            .unwrap(),
    );
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    super::click_at(&mut world, [60.0, 10.0]);
    tap_key(&mut world, &[], "Enter");
    {
        let store = world.resource::<UiDocumentStore>();
        let state = store.get(entity).unwrap();
        let tree = state.element_handle("tree").unwrap();
        assert_eq!(
            crate::presentation_selected_keys(state, tree),
            Ok(vec![key(1)])
        );
        assert_eq!(
            crate::presentation_tree_expanded(state, tree, &key(1)),
            Ok(false)
        );
    }
    super::click_at(&mut world, [60.0, 30.0]);
    for (press, release) in [([8.0, 10.0], [60.0, 10.0]), ([60.0, 10.0], [8.0, 10.0])] {
        super::pointer_frame(&mut world, press, &["LeftButton"]);
        super::pointer_frame(&mut world, release, &[]);
        let store = world.resource::<UiDocumentStore>();
        let state = store.get(entity).unwrap();
        let tree = state.element_handle("tree").unwrap();
        assert_eq!(
            crate::presentation_selected_keys(state, tree),
            Ok(vec![key(4)])
        );
        assert_eq!(
            crate::presentation_tree_expanded(state, tree, &key(1)),
            Ok(false)
        );
    }
    for button in ["RightButton", "MiddleButton"] {
        super::pointer_frame(&mut world, [8.0, 10.0], &[button]);
        super::pointer_frame(&mut world, [8.0, 10.0], &[]);
        let store = world.resource::<UiDocumentStore>();
        let state = store.get(entity).unwrap();
        assert_eq!(
            crate::presentation_tree_expanded(
                state,
                state.element_handle("tree").unwrap(),
                &key(1)
            ),
            Ok(false),
            "{button} must not invoke the tree row"
        );
    }
    for expanded in [true, false] {
        let cursor = world.resource::<crate::UiActionStream>().next_cursor();
        super::click_at(&mut world, [8.0, 10.0]);
        ui_style_resolution_system(&mut world);
        ui_layout_system(&mut world);
        let store = world.resource::<UiDocumentStore>();
        let state = store.get(entity).unwrap();
        assert_eq!(
            crate::presentation_tree_expanded(
                state,
                state.element_handle("tree").unwrap(),
                &key(1)
            ),
            Ok(expanded)
        );
        assert_eq!(
            crate::presentation_selected_keys(state, state.element_handle("tree").unwrap()),
            Ok(vec![key(4)]),
            "folding must preserve the selected record"
        );
        let bytes = world
            .resource::<crate::UiActionStream>()
            .read(acacia_ui_api::UiActionCursor::new(cursor), Some(entity))
            .unwrap();
        let message = acacia_ui_api::UiMessage::parse(&bytes).unwrap();
        let batch = message.root::<acacia_ui_api::UiActionBatch>().unwrap();
        let actions = message.list(batch.events).unwrap();
        let action = actions
            .iter()
            .rev()
            .find(|action| action.changed() == Some(acacia_ui_api::UiPropertyId::VALUE))
            .unwrap();
        assert_eq!(action.collection_view.get(), state.element_handle("tree"));
        assert_eq!(
            action.collection_key.get(),
            Some(acacia_ui_api::UiCollectionKey::integer(1))
        );
        assert_eq!(message.string(action.authored_id).unwrap(), "row");
    }
}
use acacia_ui_api::{UiCollectionId, UiCommandError};

#[test]
fn tree_touch_disclosure_uses_the_transformed_gutter() {
    let markup = MARKUP.replace("width: 200px; height: 100px;", "width: 200px; height: 100px; transform: translate(40px, 20px) scale(2); transform-origin: 0 0;");
    let (mut world, entity) = input_canvas(&markup, 500, 500);
    fill(
        world
            .resource_mut::<UiDocumentStore>()
            .get_mut(entity)
            .unwrap(),
    );
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    for point in [[56.0, 40.0], [160.0, 40.0]] {
        for held in [true, false] {
            super::drive_contacts(&mut world, &[(1, point, held)]);
            super::route_frame(&mut world);
        }
        ui_style_resolution_system(&mut world);
        ui_layout_system(&mut world);
        let store = world.resource::<UiDocumentStore>();
        let state = store.get(entity).unwrap();
        assert_eq!(
            crate::presentation_tree_expanded(
                state,
                state.element_handle("tree").unwrap(),
                &key(1)
            ),
            Ok(true)
        );
    }
    let store = world.resource::<UiDocumentStore>();
    let state = store.get(entity).unwrap();
    assert_eq!(
        crate::presentation_selected_keys(state, state.element_handle("tree").unwrap()),
        Ok(vec![key(1)])
    );
}

const MARKUP: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; }
tree-view { width: 200px; height: 100px; }
</style><ui-template name="row"><div id="row" data-item-key="$key" data-bind-text="$key"></div></ui-template>
</head><body><tree-view id="tree" selection-mode="multiple" item-height="20" overscan="1" data-items="rows" data-item-template="row"></tree-view>
<tree-view id="other" item-height="20" data-items="rows" data-item-template="row"></tree-view></body></html>"#;

fn key(value: i64) -> UiSelectionKey {
    UiSelectionKey::Integer(value)
}
fn record(value: i64, parent: Option<i64>) -> UiCollectionRecord {
    let mut record = UiCollectionRecord::new(key(value), vec![]);
    record.parent = parent.map(key);
    record
}
fn collection() -> UiCollectionId {
    UiCollectionId::from_name("rows")
}
fn fill(state: &mut MountedUiInstance) {
    crate::replace_presentation_collection(
        state,
        collection(),
        vec![
            record(1, None),
            record(2, Some(1)),
            record(3, Some(2)),
            record(4, None),
            UiCollectionRecord::new(UiSelectionKey::Text("1".into()), vec![]),
        ],
    )
    .unwrap();
}
fn projected(state: &MountedUiInstance, view: usize) -> Vec<UiSelectionKey> {
    state
        .collections
        .projection(view)
        .unwrap()
        .mounted
        .iter()
        .map(|(key, _)| key.clone())
        .collect()
}

#[test]
fn tree_expansion_uses_full_keys_and_one_recycler_per_view() {
    let (mut world, entity) = input_canvas(MARKUP, 300, 300);
    {
        let state = world
            .resource_mut::<UiDocumentStore>()
            .get_mut(entity)
            .unwrap();
        fill(state);
        assert_eq!(
            projected(state, 0),
            vec![key(1), key(4), UiSelectionKey::Text("1".into())]
        );
        let tree = state.element_handle("tree").unwrap();
        crate::set_presentation_tree_expanded(state, tree, &key(1), true).unwrap();
        crate::set_presentation_tree_expanded(state, tree, &key(2), true).unwrap();
        assert_eq!(
            crate::presentation_tree_expanded(state, tree, &UiSelectionKey::Text("1".into())),
            Ok(false)
        );
        assert_eq!(
            projected(state, 1),
            vec![key(1), key(4), UiSelectionKey::Text("1".into())]
        );
    }
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    {
        let state = world
            .resource_mut::<UiDocumentStore>()
            .get_mut(entity)
            .unwrap();
        assert_eq!(
            projected(state, 0),
            vec![
                key(1),
                key(2),
                key(3),
                key(4),
                UiSelectionKey::Text("1".into())
            ]
        );
        let tree = state.element_handle("tree").unwrap();
        let root = state.collection_item_handle(tree, &key(1), "row").unwrap();
        let child = state.collection_item_handle(tree, &key(3), "row").unwrap();
        let parent = state.collection_item_handle(tree, &key(2), "row").unwrap();
        let semantics = state.derive_semantics();
        assert_eq!(semantics.get(child).unwrap().level, Some(3));
        assert_eq!(semantics.get(child).unwrap().parent, Some(parent));
        assert_eq!(semantics.get(root).unwrap().state.expanded, Some(true));
        crate::set_presentation_selected_keys(state, tree, &[key(3)]).unwrap();
        crate::set_presentation_tree_expanded(state, tree, &key(1), false).unwrap();
        assert_eq!(state.resolve(child), Err(crate::UiHandleRefusal::Stale));
        assert_eq!(
            crate::presentation_selected_keys(state, tree),
            Ok(vec![key(3)])
        );
        crate::set_presentation_tree_expanded(state, tree, &key(1), true).unwrap();
        assert_eq!(
            crate::presentation_tree_expanded(state, tree, &key(2)),
            Ok(true)
        );
        assert_eq!(
            state.collection_item_handle(tree, &key(1), "row"),
            Some(root)
        );
    }
}

#[test]
fn tree_rejects_missing_parents_and_cycles_without_mutation() {
    let mut state =
        MountedUiInstance::new(std::sync::Arc::new(crate::tests::document(MARKUP)), None);
    fill(&mut state);
    let original = crate::presentation_collection(&state, collection()).unwrap();
    let nodes = state.nodes.len();
    for records in [
        vec![record(1, Some(9))],
        vec![record(1, Some(1))],
        vec![record(1, Some(2)), record(2, Some(3)), record(3, Some(1))],
    ] {
        assert_eq!(
            crate::replace_presentation_collection(&mut state, collection(), records),
            Err(UiCommandError::TransactionRejected)
        );
        assert_eq!(
            crate::presentation_collection(&state, collection()),
            Ok(original.clone())
        );
        assert_eq!(state.nodes.len(), nodes);
    }
    assert_eq!(
        crate::apply_presentation_collection_diff(
            &mut state,
            collection(),
            &[crate::UiCollectionChange::Remove { key: key(1) }]
        ),
        Err(UiCommandError::TransactionRejected)
    );
    assert_eq!(
        crate::apply_presentation_collection_diff(
            &mut state,
            collection(),
            &[crate::UiCollectionChange::Move {
                key: key(2),
                after: Some(key(4))
            }]
        ),
        Err(UiCommandError::TransactionRejected)
    );
    crate::apply_presentation_collection_diff(
        &mut state,
        collection(),
        &[
            crate::UiCollectionChange::Remove { key: key(1) },
            crate::UiCollectionChange::Remove { key: key(2) },
            crate::UiCollectionChange::Remove { key: key(3) },
        ],
    )
    .unwrap();
}

#[test]
pub(super) fn tree_keyboard_expands_and_navigates_the_hierarchy() {
    let (mut world, entity) = input_canvas(MARKUP, 300, 300);
    {
        let state = world
            .resource_mut::<UiDocumentStore>()
            .get_mut(entity)
            .unwrap();
        fill(state);
        let root = state
            .collection_item_handle(state.element_handle("tree").unwrap(), &key(1), "row")
            .unwrap();
        state.focused_node = Some(state.resolve(root).unwrap());
    }
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    tap_key(&mut world, &[], "ArrowRight");
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    tap_key(&mut world, &[], "ArrowRight");
    {
        let store = world.resource::<UiDocumentStore>();
        let state = store.get(entity).unwrap();
        let child = state
            .collection_item_handle(state.element_handle("tree").unwrap(), &key(2), "row")
            .unwrap();
        assert_eq!(state.focused_node, Some(state.resolve(child).unwrap()));
    }
    tap_key(&mut world, &[], "ArrowLeft");
    tap_key(&mut world, &[], "ArrowLeft");
    let store = world.resource::<UiDocumentStore>();
    let state = store.get(entity).unwrap();
    assert_eq!(
        crate::presentation_tree_expanded(state, state.element_handle("tree").unwrap(), &key(1)),
        Ok(false)
    );
}

#[test]
fn tree_virtualizes_expanded_children_in_the_existing_pool() {
    let (mut world, entity) = input_canvas(MARKUP, 300, 300);
    {
        let state = world
            .resource_mut::<UiDocumentStore>()
            .get_mut(entity)
            .unwrap();
        let records = std::iter::once(record(0, None))
            .chain((1..=1000).map(|index| record(index, Some(0))))
            .collect();
        crate::replace_presentation_collection(state, collection(), records).unwrap();
        crate::set_presentation_tree_expanded(
            state,
            state.element_handle("tree").unwrap(),
            &key(0),
            true,
        )
        .unwrap();
    }
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    let store = world.resource::<UiDocumentStore>();
    let state = store.get(entity).unwrap();
    assert!(state.collections.projection(0).unwrap().items.len() <= 7);
    assert_eq!(
        state.collections.projection(0).unwrap().rows.total(),
        20_020.0
    );
    assert_eq!(state.collections.projection(1).unwrap().mounted.len(), 1);
}
