use super::{UiDocumentStore, input_canvas, ui_layout_system, ui_style_resolution_system};
use acacia_ui_api::UiCollectionId;
use acacia_ui_mount::test_support::systems::table::{MARKUP, fill, key, record};
use acacia_ui_mount::{MountedUiInstance, UiSelectionKey};

fn projected(state: &MountedUiInstance) -> Vec<UiSelectionKey> {
    state
        .collections
        .projection(0)
        .unwrap()
        .mounted
        .iter()
        .map(|(key, _)| key.clone())
        .collect()
}

#[test]
pub(in crate::systems) fn table_pointer_and_keyboard_sort_preserve_keys_and_source_records() {
    let (mut world, entity) = input_canvas(MARKUP, 400, 300);
    let source = vec![record(1, "Beta"), record(2, "Alpha"), record(3, "Alpha")];
    fill(
        world
            .resource_mut::<UiDocumentStore>()
            .get_mut(entity)
            .unwrap(),
        source.clone(),
    );
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    {
        let state = world
            .resource_mut::<UiDocumentStore>()
            .get_mut(entity)
            .unwrap();
        acacia_ui_mount::set_presentation_selected_key(
            state,
            state.element_handle("table").unwrap(),
            Some(key(1)),
        )
        .unwrap();
    }
    super::click_at(&mut world, [8.0, 10.0]);
    ui_layout_system(&mut world);
    {
        let state = world
            .resource_mut::<UiDocumentStore>()
            .get_mut(entity)
            .unwrap();
        assert_eq!(projected(state), vec![key(2), key(3), key(1)]);
        assert_eq!(
            acacia_ui_mount::presentation_selected_index(
                state,
                state.element_handle("table").unwrap()
            ),
            Ok(Some(2))
        );
        let header = state.element_handle("label-header").unwrap();
        assert_eq!(
            state
                .derive_semantics()
                .get(header)
                .unwrap()
                .table
                .unwrap()
                .sort_ascending,
            Some(true)
        );
        state.focused_node = Some(state.resolve(header).unwrap());
    }
    super::tap_key(&mut world, &[], "Enter");
    ui_layout_system(&mut world);
    let store = world.resource::<UiDocumentStore>();
    let state = store.get(entity).unwrap();
    assert_eq!(projected(state), vec![key(1), key(2), key(3)]);
    assert_eq!(
        acacia_ui_mount::presentation_selected_index(state, state.element_handle("table").unwrap()),
        Ok(Some(0))
    );
    assert_eq!(
        acacia_ui_mount::presentation_collection(state, UiCollectionId::from_name("rows")),
        Ok(source)
    );
    let stream = world.resource::<acacia_ui_mount::UiActionStream>();
    assert!(
        stream
            .iter_with_arena()
            .any(|(record, _)| record.event.changed() == Some(acacia_ui_api::UiPropertyId::VALUE))
    );
}
