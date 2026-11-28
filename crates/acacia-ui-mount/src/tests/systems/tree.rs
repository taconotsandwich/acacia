use super::{UiDocumentStore, input_canvas, ui_layout_system, ui_style_resolution_system};
use crate::{MountedUiInstance, UiSelectionKey};
use acacia_ui_api::UiCommandError;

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
    let mut state = MountedUiInstance::new(
        std::sync::Arc::new(crate::test_support::document(MARKUP)),
        None,
    );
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

use crate::test_support::systems::tree::{MARKUP, collection, fill, key, projected, record};
