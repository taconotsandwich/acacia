use super::{UiDocumentStore, input_canvas, ui_layout_system, ui_style_resolution_system};
use crate::{MountedUiInstance, UiCollectionRecord, UiSelectionKey};
use acacia_ui_api::UiCollectionId;

fn key(index: i64) -> UiSelectionKey {
    UiSelectionKey::Integer(index)
}

fn markup(policy: &str) -> String {
    format!(
        r#"<html><head><style>
    html, body {{ margin: 0; padding: 0; width: 100%; height: 100%; }}
    list-view {{ width: 200px; height: 100px; }}
    .row {{ height: 40px; }}
    </style><ui-template name="row"><div id="row" class="row" data-item-key="$key">
    <span id="position" data-bind-text="$index"></span></div></ui-template></head><body>
    <list-view id="list" data-items="rows" data-item-template="row" {policy}></list-view>
    </body></html>"#
    )
}

fn fill(state: &mut MountedUiInstance) {
    crate::replace_presentation_collection(
        state,
        UiCollectionId::from_name("rows"),
        (0..1000)
            .map(|index| UiCollectionRecord::new(key(index), vec![]))
            .collect(),
    )
    .unwrap();
}

fn list(state: &MountedUiInstance) -> u32 {
    state
        .resolve(state.element_handle("list").unwrap())
        .unwrap()
}

#[test]
pub(in crate::systems) fn fixed_virtual_list_bounds_projection_recycles_and_keeps_absolute_indices()
{
    let (mut world, entity) = input_canvas(&markup("item-height=\"20\" overscan=\"1\""), 300, 200);
    fill(
        world
            .resource_mut::<UiDocumentStore>()
            .get_mut(entity)
            .unwrap(),
    );
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    let old;
    {
        let state = world
            .resource_mut::<UiDocumentStore>()
            .get_mut(entity)
            .unwrap();
        let list = list(state);
        let area = crate::systems::scroll::area(state.scroll_view(), list).unwrap();
        assert_eq!(area.content[1], 20_000.0);
        let projection = state.collections.projection(0).unwrap();
        assert_eq!(projection.mounted.len(), 6);
        old = state
            .collection_item_handle(state.identify(list), &key(0), "position")
            .unwrap();
        crate::systems::scroll::scroll_to(state, list, [0.0, 2000.0]).unwrap();
    }
    ui_layout_system(&mut world);
    {
        let store = world.resource::<UiDocumentStore>();
        let state = store.get(entity).unwrap();
        assert_eq!(state.resolve(old), Err(crate::UiHandleRefusal::Stale));
        let projection = state.collections.projection(0).unwrap();
        assert_eq!(projection.mounted.len(), 7);
        assert!(projection.items.len() <= 7);
        let position = state
            .collection_item_handle(state.identify(list(state)), &key(100), "position")
            .unwrap();
        assert_eq!(state.read_text(position), Ok(Some("100".into())));
        let row = state
            .collection_item_handle(state.identify(list(state)), &key(100), "row")
            .unwrap();
        let rect = state.layout_rect(state.resolve(row).unwrap()).unwrap();
        assert_eq!(rect.height, 20.0);
        assert_eq!(rect.y, 0.0);
    }
}

#[test]
fn virtual_list_reorder_keeps_the_visible_key_and_offset_within_it() {
    let (mut world, entity) = input_canvas(&markup("item-height=\"20\" overscan=\"1\""), 300, 200);
    fill(
        world
            .resource_mut::<UiDocumentStore>()
            .get_mut(entity)
            .unwrap(),
    );
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    {
        let state = world
            .resource_mut::<UiDocumentStore>()
            .get_mut(entity)
            .unwrap();
        crate::systems::scroll::scroll_to(state, list(state), [0.0, 2007.0]).unwrap();
    }
    ui_layout_system(&mut world);
    let before;
    {
        let state = world
            .resource_mut::<UiDocumentStore>()
            .get_mut(entity)
            .unwrap();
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
    assert_eq!(state.nodes[list(state) as usize].scroll_offset[1], 1987.0);
    assert_eq!(
        state.layout_rect(state.resolve(before).unwrap()).unwrap().y,
        -7.0
    );
    let position = state
        .collection_item_handle(state.identify(list(state)), &key(100), "position")
        .unwrap();
    assert_eq!(state.read_text(position), Ok(Some("99".into())));
}

#[test]
pub(in crate::systems) fn variable_virtual_list_corrects_estimates_without_moving_the_visible_record()
 {
    let (mut world, entity) = input_canvas(
        &markup("estimated-item-height=\"20\" overscan=\"1\""),
        300,
        200,
    );
    fill(
        world
            .resource_mut::<UiDocumentStore>()
            .get_mut(entity)
            .unwrap(),
    );
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    let anchor;
    let within;
    {
        let state = world
            .resource_mut::<UiDocumentStore>()
            .get_mut(entity)
            .unwrap();
        let projection = state.collections.projection(0).unwrap();
        assert!(projection.mounted.len() <= 5);
        assert_eq!(projection.rows.heights[0].1, 40.0);
        let index = projection
            .rows
            .offsets
            .partition_point(|top| *top <= 1007.0)
            - 1;
        anchor = projection.rows.heights[index].0.clone();
        within = 1007.0 - projection.rows.offsets[index];
        crate::systems::scroll::scroll_to(state, list(state), [0.0, 1007.0]).unwrap();
    }
    ui_layout_system(&mut world);
    let store = world.resource::<UiDocumentStore>();
    let state = store.get(entity).unwrap();
    let handle = state
        .collection_item_handle(state.identify(list(state)), &anchor, "row")
        .unwrap();
    let rect = state.layout_rect(state.resolve(handle).unwrap()).unwrap();
    assert_eq!(rect.y, -within);
    assert_eq!(rect.height, 40.0);
    assert!(state.collections.projection(0).unwrap().items.len() <= 8);
}

#[test]
fn virtual_list_relayouts_extent_changes_outside_the_visible_window() {
    let (mut world, entity) = input_canvas(&markup("item-height=\"20\" overscan=\"1\""), 300, 200);
    fill(
        world
            .resource_mut::<UiDocumentStore>()
            .get_mut(entity)
            .unwrap(),
    );
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    {
        let state = world
            .resource_mut::<UiDocumentStore>()
            .get_mut(entity)
            .unwrap();
        crate::apply_presentation_collection_diff(
            state,
            UiCollectionId::from_name("rows"),
            &[crate::UiCollectionChange::Insert {
                after: Some(key(999)),
                record: UiCollectionRecord::new(key(1000), vec![]),
            }],
        )
        .unwrap();
        super::set_inline_style_property(state, list(state), "row-gap", &super::px_value(5.0));
    }
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    let store = world.resource::<UiDocumentStore>();
    let state = store.get(entity).unwrap();
    let projection = state.collections.projection(0).unwrap();
    assert_eq!(projection.rows.total(), 25_020.0);
    assert_eq!(
        state
            .layout_tree
            .layout(projection.rows.spacer.unwrap())
            .height,
        25_020.0
    );
    let row = state
        .collection_item_handle(state.identify(list(state)), &key(1), "row")
        .unwrap();
    assert_eq!(
        state.layout_rect(state.resolve(row).unwrap()).unwrap().y,
        25.0
    );
}
