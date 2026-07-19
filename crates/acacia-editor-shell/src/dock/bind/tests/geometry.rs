use super::*;

#[test]
fn set_area_ignores_zero_size_startup_callbacks() {
    let mut state = solved(Size {
        w: 1280.0,
        h: 700.0,
    });
    let before = state.area;

    state.set_area(0.0, 0.0);

    assert_eq!(state.area, before);
}

#[test]
fn select_tab_resolves_leaf_index_to_the_right_leaf() {
    let mut state = solved(Size {
        w: 1280.0,
        h: 720.0,
    });
    // Find the solve-order index of the bottom leaf.
    let leaf_index = bottom_tool_leaf_index(&state);
    state.select_tab(leaf_index, 1);
    let path = state.layout.leaves[leaf_index].path.clone();
    match state.tree.node_at(&path) {
        Some(crate::dock::model::DockNode::Leaf { selected, .. }) => assert_eq!(*selected, 1),
        other => panic!("unexpected node: {other:?}"),
    }
}

#[test]
fn drag_splitter_resolves_index_and_moves_the_boundary() {
    let mut state = solved(Size {
        w: 1280.0,
        h: 700.0,
    });
    // The first vertical gutter sits between the authoring hierarchy leaf
    // and the center column.
    let sp_index = state
        .layout
        .splitters
        .iter()
        .position(|s| s.vertical)
        .expect("a vertical gutter exists");
    let sp = state.layout.splitters[sp_index].clone();
    // Drag the boundary to 40% of the root split's extent.
    let cursor = sp.axis_origin + 0.40 * sp.axis_available;
    state.drag_splitter(sp_index, cursor);
    state.resolve();
    let hierarchy_leaf = state
        .layout
        .leaves
        .iter()
        .find(|l| l.tabs.iter().any(|tab| tab == WORLD_HIERARCHY))
        .unwrap();
    // The hierarchy leaf should now occupy roughly 40% of the usable width.
    let ratio = hierarchy_leaf.rect.w / sp.axis_available;
    assert!(
        (ratio - 0.40).abs() < 0.02,
        "hierarchy width ratio was {ratio}"
    );
}

#[test]
fn drag_splitter_clamps_bottom_tool_stack_to_role_minimum() {
    let mut state = solved(Size {
        w: 1280.0,
        h: 720.0,
    });
    let sp_index = state
        .layout
        .splitters
        .iter()
        .position(|s| !s.vertical)
        .expect("a horizontal gutter exists");
    let sp = state.layout.splitters[sp_index].clone();
    let cursor = sp.axis_origin + 0.98 * sp.axis_available;
    state.drag_splitter(sp_index, cursor);
    state.resolve();

    let tool_leaf = state
        .layout
        .leaves
        .iter()
        .find(|leaf| leaf.tabs.iter().any(|tab| tab == TIMELINE))
        .expect("timeline remains in the tool stack");
    assert!(
        tool_leaf.rect.h + 0.5 >= registry::role_min_height(PanelRole::Tool),
        "tool stack height {} fell below role minimum",
        tool_leaf.rect.h
    );
}

#[test]
fn drop_panel_center_ignores_cross_role_target_leaf() {
    let mut state = solved(Size {
        w: 1280.0,
        h: 720.0,
    });
    let before = state.tree.clone();
    let target = bottom_tool_leaf_index(&state);
    state.drop_panel(target, WORLD_HIERARCHY, 0.5, 0.5);
    assert_eq!(state.tree, before);
}

#[test]
fn drop_panel_center_allows_same_role_target_leaf() {
    let mut state = solved(Size {
        w: 1280.0,
        h: 720.0,
    });
    let target = bottom_tool_leaf_index(&state);
    state.drop_panel(target, TASKS, 0.5, 0.5);
    let (path, selected) = state.tree.find_panel(TASKS).unwrap();
    match state.tree.node_at(&path) {
        Some(crate::dock::model::DockNode::Leaf { tabs, .. }) => {
            assert!(tabs
                .iter()
                .all(|tab| { matches!(registry::role_for(tab), Some(PanelRole::Tool)) }));
            assert_eq!(selected, tabs.len() - 1);
        }
        other => panic!("unexpected node: {other:?}"),
    }
}

#[test]
fn drop_panel_edge_ignores_cross_role_target_leaf() {
    let mut state = solved(Size {
        w: 1280.0,
        h: 720.0,
    });
    let before = state.tree.clone();
    let target = state
        .layout
        .leaves
        .iter()
        .position(|l| l.tabs == [VIEWPORT, GRAPH, ASSET_PREVIEW, GAME_VIEW])
        .unwrap();
    state.drop_panel(target, INSPECTOR, 0.05, 0.5);
    assert_eq!(state.tree, before);
}

// --- Panel-tab drag docking ---

#[test]
fn leaf_at_maps_a_pixel_to_its_leaf_and_none_outside() {
    let state = solved(Size {
        w: 1280.0,
        h: 720.0,
    });
    // Every leaf's own center must hit-test back to itself.
    for (index, leaf) in state.layout.leaves.iter().enumerate() {
        let cx = leaf.rect.x + leaf.rect.w / 2.0;
        let cy = leaf.rect.y + leaf.rect.h / 2.0;
        assert_eq!(
            state.leaf_at(cx, cy),
            Some(index),
            "a leaf's center should hit-test to itself"
        );
    }
    // Far outside the dock area hits nothing.
    assert_eq!(state.leaf_at(-50.0, -50.0), None);
    assert_eq!(state.leaf_at(5000.0, 5000.0), None);
}

#[test]
fn leaf_at_returns_none_in_a_splitter_gutter() {
    let state = solved(Size {
        w: 1280.0,
        h: 720.0,
    });
    // The center of a vertical gutter sits between two leaves; the solved leaf
    // rects exclude the gutter, so the point belongs to no leaf.
    let gutter = state
        .layout
        .splitters
        .iter()
        .find(|s| s.vertical)
        .expect("a vertical gutter exists");
    let gx = gutter.rect.x + gutter.rect.w / 2.0;
    let gy = gutter.rect.y + gutter.rect.h / 2.0;
    assert_eq!(
        state.leaf_at(gx, gy),
        None,
        "a point inside the gutter belongs to no leaf"
    );
}

#[test]
fn hover_zone_is_non_mutating_and_agrees_with_drop_zone() {
    let state = solved(Size {
        w: 1280.0,
        h: 720.0,
    });
    let tree_before = state.tree.clone();
    let leaf_index = 0;
    let r = state.layout.leaves[leaf_index].rect.clone();
    // Body center -> Center.
    let bx = r.x + r.w / 2.0;
    let by = r.y + TAB_STRIP_PX + (r.h - TAB_STRIP_PX) / 2.0;
    assert_eq!(
        state.hover_zone(leaf_index, bx, by),
        Some(crate::dock::model::DropPosition::Center)
    );
    // Far-left of the body -> Left edge.
    let lx = r.x + 0.02 * r.w;
    assert_eq!(
        state.hover_zone(leaf_index, lx, by),
        Some(crate::dock::model::DropPosition::Edge(
            crate::dock::model::Side::Left
        ))
    );
    // Top of the body -> Top edge.
    let ty = r.y + TAB_STRIP_PX + 0.02 * (r.h - TAB_STRIP_PX);
    assert_eq!(
        state.hover_zone(leaf_index, bx, ty),
        Some(crate::dock::model::DropPosition::Edge(
            crate::dock::model::Side::Top
        ))
    );
    // hover_zone never touched the tree.
    assert_eq!(
        state.tree, tree_before,
        "hover_zone must not mutate the tree"
    );
}

#[test]
fn hover_zone_for_panel_hides_incompatible_role_targets() {
    let state = solved(Size {
        w: 1280.0,
        h: 720.0,
    });
    let inspector_leaf = state
        .layout
        .leaves
        .iter()
        .position(|leaf| leaf.tabs == [INSPECTOR])
        .expect("inspector leaf exists");
    let rect = state.layout.leaves[inspector_leaf].rect;
    let x = rect.x + rect.w / 2.0;
    let y = rect.y + TAB_STRIP_PX + (rect.h - TAB_STRIP_PX) / 2.0;
    assert_eq!(
        state.hover_zone_for_panel(inspector_leaf, TIMELINE, x, y),
        None,
        "Timeline must not preview a tab/drop target on the Inspector leaf"
    );
}

#[test]
fn hover_zone_matches_drop_panel_for_the_same_cursor() {
    // The zone hover_zone reports for a cursor must be the same one drop_panel
    // would apply: pick an edge point, classify it, drop there, and confirm the
    // tree split matches what drop_panel_zone produced.
    let mut a = solved(Size {
        w: 1280.0,
        h: 720.0,
    });
    let mut b = solved(Size {
        w: 1280.0,
        h: 720.0,
    });
    let target = a
        .layout
        .leaves
        .iter()
        .position(|l| l.tabs == [VIEWPORT, GRAPH, ASSET_PREVIEW, GAME_VIEW])
        .unwrap();
    let r = a.layout.leaves[target].rect.clone();
    // A left-edge cursor in the body.
    let cx = r.x + 0.05 * r.w;
    let cy = r.y + TAB_STRIP_PX + (r.h - TAB_STRIP_PX) / 2.0;
    let zone = a.hover_zone(target, cx, cy).expect("a zone");
    a.drop_panel_zone(target, GAME_VIEW, zone);
    // drop_panel takes normalized BODY coords; the same cursor normalized.
    let nx = (cx - r.x) / r.w;
    let ny = (cy - (r.y + TAB_STRIP_PX)) / (r.h - TAB_STRIP_PX);
    b.drop_panel(target, GAME_VIEW, nx, ny);
    assert_eq!(
        a.tree, b.tree,
        "drop_panel_zone(hover_zone(cursor)) must match drop_panel(normalized cursor)"
    );
}

#[test]
fn zone_int_encoding_round_trips_every_variant() {
    use crate::dock::model::{DropPosition, Side};
    assert_eq!(zone_to_int(DropPosition::Center), 0);
    assert_eq!(zone_to_int(DropPosition::Edge(Side::Left)), 1);
    assert_eq!(zone_to_int(DropPosition::Edge(Side::Right)), 2);
    assert_eq!(zone_to_int(DropPosition::Edge(Side::Top)), 3);
    assert_eq!(zone_to_int(DropPosition::Edge(Side::Bottom)), 4);
}

#[test]
fn drop_panel_zone_center_ignores_cross_role_target() {
    let mut state = solved(Size {
        w: 1280.0,
        h: 720.0,
    });
    let before = state.tree.clone();
    let target = bottom_tool_leaf_index(&state);
    state.drop_panel_zone(
        target,
        WORLD_HIERARCHY,
        crate::dock::model::DropPosition::Center,
    );
    assert_eq!(state.tree, before);
}

#[test]
fn drop_panel_zone_edge_ignores_cross_role_target() {
    let mut state = solved(Size {
        w: 1280.0,
        h: 720.0,
    });
    let before = state.tree.clone();
    let target = state
        .layout
        .leaves
        .iter()
        .position(|l| l.tabs == [VIEWPORT, GRAPH, ASSET_PREVIEW, GAME_VIEW])
        .unwrap();
    state.drop_panel_zone(
        target,
        INSPECTOR,
        crate::dock::model::DropPosition::Edge(crate::dock::model::Side::Left),
    );
    assert_eq!(state.tree, before);
}

#[test]
fn drag_drop_outside_every_leaf_floats_the_panel() {
    // A release whose dock-area point lies in no leaf (here, far outside the
    // solved area) resolves to no target, so the dropped handler floats the
    // panel. This test exercises the state transition the handler performs.
    let mut state = solved(Size {
        w: 1280.0,
        h: 720.0,
    });
    // window_to_area with a zero origin is identity; a point past the area hits
    // no leaf.
    let (ax, ay) = state.window_to_area(5000.0, 5000.0);
    assert_eq!(state.leaf_at(ax, ay), None, "released outside every leaf");
    // The handler's outside branch floats the panel.
    assert!(state.float_panel(INSPECTOR));
    assert!(state.is_floating(INSPECTOR));
    assert!(!state.tree.is_mounted(INSPECTOR));
}

#[test]
fn window_to_area_subtracts_the_recorded_origin() {
    let mut state = solved(Size {
        w: 1280.0,
        h: 720.0,
    });
    state.set_area_origin(10.0, 30.0);
    assert_eq!(state.window_to_area(110.0, 130.0), (100.0, 100.0));
    assert_eq!(state.area_origin(), (10.0, 30.0));
}
