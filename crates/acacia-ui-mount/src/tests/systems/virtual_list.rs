use super::{UiDocumentStore, input_canvas, ui_layout_system, ui_style_resolution_system};
use crate::UiCollectionRecord;
use acacia_ui_api::UiCollectionId;

#[test]
pub(in crate::systems) fn fixed_virtual_list_bounds_projection_recycles_and_keeps_absolute_indices() {
    crate::test_support::systems::virtual_list::fixed_virtual_list_bounds_projection_recycles_and_keeps_absolute_indices();
}

#[test]
fn virtual_list_reorder_keeps_the_visible_key_and_offset_within_it() {
    let (mut world, entity) = input_canvas(&markup("height: 20px;", "acacia-overscan=\"1\""), 300, 200);
    fill(world.resource_mut::<UiDocumentStore>().get_mut(entity).unwrap());
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    {
        let state = world.resource_mut::<UiDocumentStore>().get_mut(entity).unwrap();
        crate::systems::scroll::scroll_to(state, list(state), [0.0, 2007.0]).unwrap();
    }
    ui_layout_system(&mut world);
    let before;
    {
        let state = world.resource_mut::<UiDocumentStore>().get_mut(entity).unwrap();
        before = state
            .collection_item_handle(state.identify(list(state)), &key(100), "row")
            .unwrap();
        crate::apply_presentation_collection_diff(
            state,
            UiCollectionId::from_name("rows"),
            &[crate::UiCollectionChange::Move {
                key: key(0),
                after: Some(key(999)),
            }],
        )
        .unwrap();
    }
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    let store = world.resource::<UiDocumentStore>();
    let state = store.get(entity).unwrap();
    assert_eq!(
        state.view().live_node(list(state)).unwrap().state().scroll_offset[1],
        1987.0
    );
    assert_eq!(state.layout_rect(state.resolve(before).unwrap()).unwrap().y, -7.0);
    let position = state
        .collection_item_handle(state.identify(list(state)), &key(100), "position")
        .unwrap();
    assert_eq!(state.read_text(position), Ok(Some("99".into())));
}

#[test]
pub(in crate::systems) fn variable_virtual_list_corrects_estimates_without_moving_the_visible_record() {
    crate::test_support::systems::virtual_list::variable_virtual_list_corrects_estimates_without_moving_the_visible_record();
}

#[test]
fn virtual_list_relayouts_extent_changes_outside_the_visible_window() {
    let (mut world, entity) = input_canvas(&markup("height: 20px;", "acacia-overscan=\"1\""), 300, 200);
    fill(world.resource_mut::<UiDocumentStore>().get_mut(entity).unwrap());
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    {
        let state = world.resource_mut::<UiDocumentStore>().get_mut(entity).unwrap();
        crate::apply_presentation_collection_diff(
            state,
            UiCollectionId::from_name("rows"),
            &[crate::UiCollectionChange::Insert {
                after: Some(key(999)),
                record: UiCollectionRecord::new(key(1000), vec![]),
            }],
        )
        .unwrap();
        let list_node = list(state);
        assert!(state.live_node_mut(list_node).unwrap().write_class("gapped", true));
    }
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    let store = world.resource::<UiDocumentStore>();
    let state = store.get(entity).unwrap();
    let projection = state.collections.projection(0).unwrap();
    assert_eq!(projection.rows.total(), 25_020.0);
    assert_eq!(
        state.layout_tree.layout(projection.rows.spacer.unwrap()).height,
        25_020.0
    );
    let row = state
        .collection_item_handle(state.identify(list(state)), &key(1), "row")
        .unwrap();
    assert_eq!(state.layout_rect(state.resolve(row).unwrap()).unwrap().y, 25.0);
}

/// A list's block-end padding is room to scroll into before its last row is
/// laid out as after, so a scroll to the end stays at the end once the last
/// rows are laid out.
#[test]
fn padded_virtual_list_keeps_its_end_once_the_last_rows_are_laid_out() {
    let (mut world, entity) = input_canvas(
        &markup("height: 20px;", "acacia-overscan=\"1\" style=\"padding: 2px 4px\""),
        300,
        200,
    );
    fill(world.resource_mut::<UiDocumentStore>().get_mut(entity).unwrap());
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    {
        let state = world.resource_mut::<UiDocumentStore>().get_mut(entity).unwrap();
        let list = list(state);
        let limit = crate::systems::scroll::area(state.scroll_view(), list).unwrap().limit()[1];
        // A thousand 20px rows and 2px of block-end padding, less the 104px box.
        assert_eq!(limit, 19_898.0);
        crate::systems::scroll::scroll_to(state, list, [0.0, limit]).unwrap();
    }
    ui_layout_system(&mut world);
    let store = world.resource::<UiDocumentStore>();
    let state = store.get(entity).unwrap();
    let list = list(state);
    assert_eq!(
        crate::systems::scroll::area(state.scroll_view(), list).unwrap().limit()[1],
        19_898.0
    );
    assert_eq!(state.view().live_node(list).unwrap().state().scroll_offset[1], 19_898.0);
}

/// Rows of a fractional height add up to where the list ends one way and are
/// laid out another, so a list scrolled to its end stays exactly at the end
/// its scroll area reports.
#[test]
fn a_virtual_list_of_fractional_rows_rests_exactly_at_its_end() {
    let (mut world, entity) = input_canvas(
        &markup("height: 17.3px;", "acacia-overscan=\"1\" style=\"padding: 2px 4px\""),
        300,
        200,
    );
    fill(world.resource_mut::<UiDocumentStore>().get_mut(entity).unwrap());
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    {
        let state = world.resource_mut::<UiDocumentStore>().get_mut(entity).unwrap();
        let list = list(state);
        let limit = crate::systems::scroll::area(state.scroll_view(), list).unwrap().limit()[1];
        crate::systems::scroll::scroll_to(state, list, [0.0, limit]).unwrap();
    }
    ui_layout_system(&mut world);
    ui_layout_system(&mut world);
    let store = world.resource::<UiDocumentStore>();
    let state = store.get(entity).unwrap();
    let list = list(state);
    let limit = crate::systems::scroll::area(state.scroll_view(), list).unwrap().limit()[1];
    assert_eq!(state.view().live_node(list).unwrap().state().scroll_offset[1], limit);
}

use crate::test_support::systems::virtual_list::{fill, key, list, markup};
