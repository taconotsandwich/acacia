use super::{
    UIDocumentStore, UIWorldViews, input_canvas, ui_layout_system, ui_style_resolution_system, with_canvas_mut,
};
use acacia_ui_api::UICollectionId;
use acacia_ui_mount::UIActionQueueExt;
use acacia_ui_mount::test_support::systems::table::{MARKUP, fill, key, record};
use acacia_ui_mount::{MountedUIInstance, UISelectionKey};

pub fn table_pointer_and_keyboard_sort_preserve_keys_and_source_records() {
    let (mut world, entity) = input_canvas(MARKUP, 400, 300);
    let source = vec![record(1, "Beta"), record(2, "Alpha"), record(3, "Alpha")];
    with_canvas_mut(&mut world, entity, |world, state| {
        fill(world, state, source.clone());
    });
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    with_canvas_mut(&mut world, entity, |world, state| {
        let table = state.element_handle(world, "table").unwrap();
        acacia_ui_mount::set_presentation_selected_key(world, state, table, Some(key(1))).unwrap();
    });
    super::click_at(&mut world, [8.0, 10.0]);
    ui_layout_system(&mut world);
    with_canvas_mut(&mut world, entity, |world, state| {
        assert_eq!(projected(world, state), vec![key(2), key(3), key(1)]);
        let table = state.element_handle(world, "table").unwrap();
        assert_eq!(
            acacia_ui_mount::presentation_selected_index(world, state, table),
            Ok(Some(2))
        );
        let header = state.element_handle(world, "label-header").unwrap();
        assert_eq!(
            state
                .derive_semantics(world)
                .get(header)
                .unwrap()
                .table
                .unwrap()
                .sort_ascending,
            Some(true)
        );
        state.focused_node = Some(state.resolve(world, header).unwrap());
    });
    super::tap_key(&mut world, &[], "Enter");
    ui_layout_system(&mut world);
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(entity).unwrap();
    assert_eq!(projected(&world, state), vec![key(1), key(2), key(3)]);
    let table = state.element_handle(&world, "table").unwrap();
    assert_eq!(
        acacia_ui_mount::presentation_selected_index(&world, state, table),
        Ok(Some(0))
    );
    assert_eq!(
        acacia_ui_mount::presentation_collection(state, UICollectionId::from_name("rows")),
        Ok(source)
    );
    let queue = world.resource::<acacia_events::EngineEventQueue>();
    assert!(
        queue
            .ui_actions_with_arena()
            .into_iter()
            .any(|(record, _)| record.event.changed() == Some(acacia_ui_api::UIPropertyId::VALUE))
    );
}

pub(crate) fn projected(world: &acacia_ecs::World, state: &MountedUIInstance) -> Vec<UISelectionKey> {
    let table = state.collection_views[0].element;
    let views = UIWorldViews::new(world);
    let view = views.tree(state);
    view.element_children(table)
        .filter_map(|child| view.item_key(child).cloned())
        .collect()
}
