use super::{UIDocumentStore, input_canvas, ui_layout_system, ui_style_resolution_system};
use crate::{MountedUIInstance, UICollectionRecord, UISelectionKey};
use acacia_ui_api::UICollectionId;

pub fn key(index: i64) -> UISelectionKey {
    UISelectionKey::Integer(index)
}

pub fn markup(row_css: &str, attrs: &str) -> String {
    format!(
        r#"<!DOCTYPE html><html><head><style>
    html, body {{ margin: 0; padding: 0; width: 100%; height: 100%; }}
    acacia-list-view {{ width: 200px; height: 100px; }}
    acacia-list-view.gapped {{ row-gap: 5px; }}
    .row {{ {row_css} }}
    </style><template name="row"><div id="row" class="row" acacia-item-key="$key">
    <span id="position" acacia-bind-text="$index"></span></div></template></head><body>
    <acacia-list-view id="list" acacia-items="rows" acacia-item-template="row" {attrs}></acacia-list-view>
    </body></html>"#
    )
}

pub fn fill(world: &mut acacia_ecs::World, state: &mut MountedUIInstance) {
    crate::replace_presentation_collection(
        world,
        state,
        UICollectionId::from_name("rows"),
        (0..1000)
            .map(|index| UICollectionRecord::new(key(index), vec![]))
            .collect(),
    )
    .unwrap();
}

pub fn list(world: &acacia_ecs::World, state: &MountedUIInstance) -> acacia_core::Entity {
    let handle = state.element_handle(world, "list").unwrap();
    state.resolve(world, handle).unwrap()
}

pub fn fixed_virtual_list_bounds_projection_recycles_and_keeps_absolute_indices() {
    let (mut world, entity) = input_canvas(&markup("height: 20px;", "acacia-overscan=\"1\""), 300, 200);
    super::with_canvas_mut(&mut world, entity, fill);
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    let old = super::with_canvas_mut(&mut world, entity, |world, state| {
        let list_entity = list(world, state);
        let area = {
            let views = crate::ecs_dom::UIWorldViews::new(world);
            crate::systems::scroll::area(state.scroll_view(&views), list_entity).unwrap()
        };
        assert_eq!(area.content[1], 20_000.0);
        let projection = state.collections.projection(0).unwrap();
        assert_eq!(projection.mounted.len(), 6);
        let old = state
            .collection_item_handle(world, state.identify(list_entity), &key(0), "position")
            .unwrap();
        crate::systems::scroll::scroll_to(world, state, list_entity, [0.0, 2000.0]).unwrap();
        old
    });
    ui_layout_system(&mut world);
    {
        let store = world.resource::<UIDocumentStore>();
        let state = store.get(entity).unwrap();
        assert_eq!(state.resolve(&world, old), Err(crate::UIHandleRefusal::Stale));
        let projection = state.collections.projection(0).unwrap();
        assert_eq!(projection.mounted.len(), 7);
        let list_id = state.identify(list(&world, state));
        let position = state
            .collection_item_handle(&world, list_id, &key(100), "position")
            .unwrap();
        assert_eq!(state.read_text(&world, position), Ok(Some("100".into())));
        let row = state.collection_item_handle(&world, list_id, &key(100), "row").unwrap();
        let rect = state.layout_rect(&world, state.resolve(&world, row).unwrap()).unwrap();
        assert_eq!(rect.height, 20.0);
        assert_eq!(rect.y, 0.0);
    }
}

pub fn variable_virtual_list_corrects_estimates_without_moving_the_visible_record() {
    let (mut world, entity) = input_canvas(
        &markup(
            "min-height: 40px; contain-intrinsic-block-size: auto 20px;",
            "acacia-overscan=\"1\"",
        ),
        300,
        200,
    );
    super::with_canvas_mut(&mut world, entity, fill);
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    let (anchor, within) = super::with_canvas_mut(&mut world, entity, |world, state| {
        let projection = state.collections.projection(0).unwrap();
        assert!(projection.mounted.len() <= 5);
        assert_eq!(projection.rows.heights[0].1, 40.0);
        let index = projection.rows.offsets.partition_point(|top| *top <= 1007.0) - 1;
        let anchor = projection.rows.heights[index].0.clone();
        let within = 1007.0 - projection.rows.offsets[index];
        let list_entity = list(world, state);
        crate::systems::scroll::scroll_to(world, state, list_entity, [0.0, 1007.0]).unwrap();
        (anchor, within)
    });
    ui_layout_system(&mut world);
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(entity).unwrap();
    let list_id = state.identify(list(&world, state));
    let handle = state.collection_item_handle(&world, list_id, &anchor, "row").unwrap();
    let rect = state
        .layout_rect(&world, state.resolve(&world, handle).unwrap())
        .unwrap();
    assert_eq!(rect.y, -within);
    assert_eq!(rect.height, 40.0);
    assert!(state.collections.projection(0).unwrap().mounted.len() <= 8);
}
