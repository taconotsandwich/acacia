use super::{UIDocumentStore, input_canvas, ui_layout_system, ui_style_resolution_system};
use crate::UICollectionRecord;
use crate::ecs_dom::UIWorldViews;
use crate::test_support::systems::with_canvas_mut;
use acacia_ui_api::UICollectionId;

#[test]
pub(in crate::systems) fn fixed_virtual_list_bounds_projection_recycles_and_keeps_absolute_indices() {
    crate::test_support::systems::virtual_list::fixed_virtual_list_bounds_projection_recycles_and_keeps_absolute_indices();
}

#[test]
fn virtual_list_reorder_keeps_the_visible_key_and_offset_within_it() {
    let (mut world, entity) = input_canvas(&markup("height: 20px;", "acacia-overscan=\"1\""), 300, 200);
    with_canvas_mut(&mut world, entity, fill);
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    with_canvas_mut(&mut world, entity, |world, state| {
        let list_entity = list(world, state);
        crate::systems::scroll::scroll_to(world, state, list_entity, [0.0, 2007.0]).unwrap();
    });
    ui_layout_system(&mut world);
    let before = with_canvas_mut(&mut world, entity, |world, state| {
        let list_id = state.identify(list(world, state));
        let before = state.collection_item_handle(world, list_id, &key(100), "row").unwrap();
        crate::apply_presentation_collection_diff(
            world,
            state,
            UICollectionId::from_name("rows"),
            &[crate::UICollectionChange::Move {
                key: key(0),
                after: Some(key(999)),
            }],
        )
        .unwrap();
        before
    });
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(entity).unwrap();
    let list_entity = list(&world, state);
    assert_eq!(
        world
            .get::<crate::components::UILayoutState>(list_entity)
            .unwrap()
            .scroll_offset[1],
        1987.0
    );
    assert_eq!(
        state
            .layout_rect(&world, state.resolve(&world, before).unwrap())
            .unwrap()
            .y,
        -7.0
    );
    let position = state
        .collection_item_handle(&world, state.identify(list_entity), &key(100), "position")
        .unwrap();
    assert_eq!(state.read_text(&world, position), Ok(Some("99".into())));
}

#[test]
pub(in crate::systems) fn variable_virtual_list_corrects_estimates_without_moving_the_visible_record() {
    crate::test_support::systems::virtual_list::variable_virtual_list_corrects_estimates_without_moving_the_visible_record();
}

#[test]
fn virtual_list_relayouts_extent_changes_outside_the_visible_window() {
    let (mut world, entity) = input_canvas(&markup("height: 20px;", "acacia-overscan=\"1\""), 300, 200);
    with_canvas_mut(&mut world, entity, fill);
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    with_canvas_mut(&mut world, entity, |world, state| {
        crate::apply_presentation_collection_diff(
            world,
            state,
            UICollectionId::from_name("rows"),
            &[crate::UICollectionChange::Insert {
                after: Some(key(999)),
                record: UICollectionRecord::new(key(1000), vec![]),
            }],
        )
        .unwrap();
        let list_node = list(world, state);
        assert!(state.write_class_slot(world, list_node, "gapped", true));
    });
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(entity).unwrap();
    let projection = state.collections.projection(0).unwrap();
    assert_eq!(projection.rows.total(), 25_020.0);
    assert_eq!(
        state.layout_tree.layout(projection.rows.spacer.unwrap()).height,
        25_020.0
    );
    let list_id = state.identify(list(&world, state));
    let row = state.collection_item_handle(&world, list_id, &key(1), "row").unwrap();
    assert_eq!(
        state
            .layout_rect(&world, state.resolve(&world, row).unwrap())
            .unwrap()
            .y,
        25.0
    );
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
    with_canvas_mut(&mut world, entity, fill);
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    with_canvas_mut(&mut world, entity, |world, state| {
        let list_entity = list(world, state);
        let limit = {
            let views = UIWorldViews::new(world);
            crate::systems::scroll::area(state.scroll_view(&views), list_entity)
                .unwrap()
                .limit()[1]
        };
        // A thousand 20px rows and 2px of block-end padding, less the 104px box.
        assert_eq!(limit, 19_898.0);
        crate::systems::scroll::scroll_to(world, state, list_entity, [0.0, limit]).unwrap();
    });
    ui_layout_system(&mut world);
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(entity).unwrap();
    let list_entity = list(&world, state);
    let views = UIWorldViews::new(&world);
    assert_eq!(
        crate::systems::scroll::area(state.scroll_view(&views), list_entity)
            .unwrap()
            .limit()[1],
        19_898.0
    );
    assert_eq!(
        world
            .get::<crate::components::UILayoutState>(list_entity)
            .unwrap()
            .scroll_offset[1],
        19_898.0
    );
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
    with_canvas_mut(&mut world, entity, fill);
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    with_canvas_mut(&mut world, entity, |world, state| {
        let list_entity = list(world, state);
        let limit = {
            let views = UIWorldViews::new(world);
            crate::systems::scroll::area(state.scroll_view(&views), list_entity)
                .unwrap()
                .limit()[1]
        };
        crate::systems::scroll::scroll_to(world, state, list_entity, [0.0, limit]).unwrap();
    });
    ui_layout_system(&mut world);
    ui_layout_system(&mut world);
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(entity).unwrap();
    let list_entity = list(&world, state);
    let views = UIWorldViews::new(&world);
    let limit = crate::systems::scroll::area(state.scroll_view(&views), list_entity)
        .unwrap()
        .limit()[1];
    assert_eq!(
        world
            .get::<crate::components::UILayoutState>(list_entity)
            .unwrap()
            .scroll_offset[1],
        limit
    );
}

#[test]
fn virtual_list_template_root_matches_default_pseudo_class() {
    let html = concat!(
        r#"<!DOCTYPE html><html><head><style>"#,
        r#"acacia-list-view { width: 200px; height: 100px; }"#,
        r#"input { height: 24px; } input:default { height: 48px; }"#,
        r#"</style><template name="row"><input id="row" type="checkbox" checked acacia-item-key="$key">"#,
        r#"</template></head><body>"#,
        r#"<acacia-list-view id="list" acacia-items="rows" acacia-item-template="row" acacia-overscan="1">"#,
        r#"</acacia-list-view></body></html>"#,
    );
    let (world, entity) = input_canvas(html, 300, 200);
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(entity).unwrap();
    assert_eq!(
        state.virtual_list_layout(&world, 0, list(&world, state)),
        Some(acacia_ui_core::compiled::collection::CompiledListLayout::Fixed {
            height: 48.0,
            overscan: 1,
        })
    );
}

use crate::test_support::systems::virtual_list::{fill, key, list, markup};
