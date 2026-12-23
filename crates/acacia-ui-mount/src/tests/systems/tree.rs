use super::{UIDocumentStore, input_canvas, ui_layout_system, ui_style_resolution_system};
use crate::test_support::systems::with_canvas_mut;
use crate::{MountedUIInstance, UISelectionKey};
use acacia_ui_api::UICommandError;

#[test]
fn tree_expansion_uses_full_keys_and_one_recycler_per_view() {
    let (mut world, entity) = input_canvas(MARKUP, 300, 300);
    with_canvas_mut(&mut world, entity, |world, state| {
        fill(world, state);
        assert_eq!(
            projected(state, 0),
            vec![key(1), key(4), UISelectionKey::Text("1".into())]
        );
        let tree = state.element_handle(world, "tree").unwrap();
        crate::set_presentation_tree_expanded(world, state, tree, &key(1), true).unwrap();
        crate::set_presentation_tree_expanded(world, state, tree, &key(2), true).unwrap();
        assert_eq!(
            crate::presentation_tree_expanded(world, state, tree, &UISelectionKey::Text("1".into())),
            Ok(false)
        );
        assert_eq!(
            projected(state, 1),
            vec![key(1), key(4), UISelectionKey::Text("1".into())]
        );
    });
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    with_canvas_mut(&mut world, entity, |world, state| {
        assert_eq!(
            projected(state, 0),
            vec![key(1), key(2), key(3), key(4), UISelectionKey::Text("1".into())]
        );
        let tree = state.element_handle(world, "tree").unwrap();
        let root = state.collection_item_handle(world, tree, &key(1), "row").unwrap();
        let child = state.collection_item_handle(world, tree, &key(3), "row").unwrap();
        let parent = state.collection_item_handle(world, tree, &key(2), "row").unwrap();
        let semantics = state.derive_semantics(world);
        assert_eq!(semantics.get(child).unwrap().level, Some(3));
        assert_eq!(semantics.get(child).unwrap().parent, Some(parent));
        assert_eq!(semantics.get(root).unwrap().state.expanded, Some(true));
        crate::set_presentation_selected_keys(world, state, tree, &[key(3)]).unwrap();
        crate::set_presentation_tree_expanded(world, state, tree, &key(1), false).unwrap();
        assert_eq!(state.resolve(world, child), Err(crate::UIHandleRefusal::Stale));
        assert_eq!(crate::presentation_selected_keys(world, state, tree), Ok(vec![key(3)]));
        crate::set_presentation_tree_expanded(world, state, tree, &key(1), true).unwrap();
        assert_eq!(crate::presentation_tree_expanded(world, state, tree, &key(2)), Ok(true));
        assert_eq!(state.collection_item_handle(world, tree, &key(1), "row"), Some(root));
    });
}

#[test]
fn tree_rejects_missing_parents_and_cycles_without_mutation() {
    let mut world = acacia_ecs::World::new();
    let canvas = world.spawn();
    let mut state = MountedUIInstance::mount(
        &mut world,
        canvas,
        std::sync::Arc::new(crate::test_support::document(MARKUP)),
        None,
    );
    fill(&mut world, &mut state);
    let original = crate::presentation_collection(&state, collection()).unwrap();
    let nodes = state.node_count(&world);
    for (records, refusal) in [
        (vec![record(1, Some(9))], UICommandError::MissingKey),
        (vec![record(1, Some(1))], UICommandError::ParentCycle),
        (
            vec![record(1, Some(2)), record(2, Some(3)), record(3, Some(1))],
            UICommandError::ParentCycle,
        ),
    ] {
        assert_eq!(
            crate::replace_presentation_collection(&mut world, &mut state, collection(), records),
            Err(refusal)
        );
        assert_eq!(
            crate::presentation_collection(&state, collection()),
            Ok(original.clone())
        );
        assert_eq!(state.node_count(&world), nodes);
    }
    assert_eq!(
        crate::apply_presentation_collection_diff(
            &mut world,
            &mut state,
            collection(),
            &[crate::UICollectionChange::Remove { key: key(1) }]
        ),
        Err(UICommandError::MissingKey),
        "a record left behind has no parent"
    );
    assert_eq!(
        crate::apply_presentation_collection_diff(
            &mut world,
            &mut state,
            collection(),
            &[crate::UICollectionChange::Move {
                key: key(2),
                after: Some(key(4))
            }]
        ),
        Err(UICommandError::MissingKey),
        "a record goes after one of its siblings"
    );
    assert_eq!(
        crate::apply_presentation_collection_diff(
            &mut world,
            &mut state,
            collection(),
            &[crate::UICollectionChange::Move {
                key: key(2),
                after: Some(key(2))
            }]
        ),
        Err(UICommandError::MissingKey),
        "a record is no sibling of itself"
    );
    let tree = state.element_handle(&world, "tree").unwrap();
    assert_eq!(
        crate::presentation_tree_expanded(&world, &state, tree, &key(9)),
        Err(UICommandError::MissingKey)
    );
    crate::apply_presentation_collection_diff(
        &mut world,
        &mut state,
        collection(),
        &[
            crate::UICollectionChange::Remove { key: key(1) },
            crate::UICollectionChange::Remove { key: key(2) },
            crate::UICollectionChange::Remove { key: key(3) },
        ],
    )
    .unwrap();
}

#[test]
fn tree_virtualizes_expanded_children_in_the_existing_pool() {
    let (mut world, entity) = input_canvas(MARKUP, 300, 300);
    with_canvas_mut(&mut world, entity, |world, state| {
        let records = std::iter::once(record(0, None))
            .chain((1..=1000).map(|index| record(index, Some(0))))
            .collect();
        crate::replace_presentation_collection(world, state, collection(), records).unwrap();
        let tree = state.element_handle(world, "tree").unwrap();
        crate::set_presentation_tree_expanded(world, state, tree, &key(0), true).unwrap();
    });
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(entity).unwrap();
    assert!(state.collections.projection(0).unwrap().mounted.len() <= 7);
    assert_eq!(state.collections.projection(0).unwrap().rows.total(), 20_020.0);
    assert_eq!(state.collections.projection(1).unwrap().mounted.len(), 1);
}

use crate::test_support::systems::tree::{MARKUP, collection, fill, key, projected, record};
