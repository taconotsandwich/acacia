use acacia_core::{GizmoTool, Vector3};
use acacia_gizmos::{GizmoAxis, GizmoConfigStore, GizmoPrimitiveBatch, GizmoRenderFrame, Gizmos3D};
use acacia_mesh::cube_mesh;
use acacia_render3d::components::MeshFilter;
use acacia_rendering_editor::viewport::ViewportRenderer;
use acacia_rendering_editor::viewport::test_support::draws_mesh;
use acacia_rendering_editor::viewport::test_support::gizmo::identity_transform;
use acacia_rendering_editor::viewport::test_support::gizmo::node_at;
use acacia_rendering3d_editor::world_view::grid::EDITOR_GRID_AXIS_THICKNESS_MULTIPLIER;
use acacia_rendering3d_editor::world_view::grid::EDITOR_GRID_BAR_PIECES;
use acacia_rendering3d_editor::world_view::grid::EDITOR_GRID_HALF_EXTENT;
use acacia_rendering3d_editor::world_view::grid::EDITOR_GRID_LINE_COUNT;
use acacia_rendering3d_editor::world_view::grid::EDITOR_GRID_LINE_THICKNESS;
use acacia_rendering3d_editor::world_view::grid::EDITOR_GRID_MINOR_COLOR;
use acacia_rendering3d_editor::world_view::grid::EDITOR_GRID_X_AXIS_COLOR;
use acacia_rendering3d_editor::world_view::grid::EDITOR_GRID_Z_AXIS_COLOR;
use acacia_rendering3d_editor::world_view::grid::build_grid_mesh;
use acacia_rendering3d_editor::world_view::grid::channels;
use glam::Vec3;

use super::overlays;

fn gizmos_3d_is_empty(r: &ViewportRenderer) -> bool {
    let mut batch = GizmoPrimitiveBatch::default();
    acacia_gizmos::engine::collect_gizmos_3d(
        &r.app.world.resource::<Gizmos3D>(),
        &GizmoConfigStore::new(),
        &mut batch,
    );
    batch.is_empty()
}

#[test]
fn gizmo_hidden_until_selection_then_follows_the_node() {
    crate::initialize_editor_registry();
    let mut r = ViewportRenderer::new(256, 256);
    r.update_gizmo();
    assert!(gizmos_3d_is_empty(&r));

    node_at(&mut r, "n", Vec3::new(2.0, 0.0, 0.0));
    r.set_selection(&["n".to_string()]);
    r.update_gizmo();
    let mut frame = GizmoRenderFrame::default();
    {
        let gizmos = r.app.world.resource::<Gizmos3D>();
        acacia_gizmos::engine::collect_gizmos_3d(&gizmos, &Default::default(), &mut frame.batch_3d);
    }
    assert!(!frame.batch_3d.segments.is_empty());
    // The X handle extends out along +X from the node it follows.
    assert!(
        frame.batch_3d.segments.iter().any(|s| s.b[0] > 2.0),
        "an X handle segment should extend past x = 2.0"
    );
}

/// A selected general node carries no transform of any kind, so the gizmo
/// draws nothing (no draw-at-origin), hit-tests/drags no-op, and frame-selected
/// returns false — the signal the shell uses to fall back to a dimensional
/// ancestor.
#[test]
fn general_node_draws_no_gizmo_and_frames_false() {
    crate::initialize_editor_registry();
    let mut r = ViewportRenderer::new(256, 256);
    // A general-node entity is mapped for picking but has no transform.
    let entity = r.app.world.spawn();
    r.entity_to_node.insert(entity, "logic".to_string());
    r.set_selection(&["logic".to_string()]);

    r.update_gizmo();
    assert!(
        gizmos_3d_is_empty(&r),
        "the gizmo must not draw for a transform-less general node"
    );
    assert_eq!(
        r.gizmo_axis_at(128.0, 128.0),
        GizmoAxis::None,
        "no gizmo handle is hit-testable on a general node"
    );
    assert!(
        !r.try_begin_gizmo_drag(128.0, 128.0, identity_transform()),
        "a general node starts no gizmo drag"
    );
    assert!(
        !r.frame_selected(),
        "frame_selected returns false on a general node (no transform to frame)"
    );
}

#[test]
fn select_tool_hides_the_gizmo_and_refuses_grabs() {
    crate::initialize_editor_registry();
    let mut r = ViewportRenderer::new(256, 256);
    node_at(&mut r, "n", Vec3::new(2.0, 0.0, 0.0));
    r.set_selection(&["n".to_string()]);

    // Move tool (default): gizmo shows and the X handle is grabbable.
    r.update_gizmo();
    assert!(r.gizmo_visible);
    assert!(!gizmos_3d_is_empty(&r));

    // Select tool: gizmo hides even with a live selection, and a grab where
    // the X handle was now misses (so the click falls through to picking).
    acacia_gizmos::engine::tick_and_clear_gizmos_3d(&mut r.app.world.resource_mut::<Gizmos3D>(), 0.0);
    r.set_gizmo_visible(false);
    r.update_gizmo();
    assert!(!r.gizmo_visible);
    assert!(gizmos_3d_is_empty(&r));
    assert!(
        !r.try_begin_gizmo_drag(128.0, 128.0, identity_transform()),
        "Select tool must not start a gizmo drag"
    );
}

#[test]
fn gizmo_move_drag_is_identity_at_start_and_axis_constrained() {
    crate::initialize_editor_registry();
    let mut r = ViewportRenderer::new(256, 256);
    node_at(&mut r, "n", Vec3::ZERO);
    r.set_selection(&["n".to_string()]);
    r.set_gizmo_tool(GizmoTool::Move);

    assert!(r.begin_gizmo_drag(GizmoAxis::X, 128.0, 128.0, identity_transform()));
    // Dragging back to the start pixel reproduces the start transform.
    let same = r.gizmo_drag_to(128.0, 128.0).unwrap();
    assert!(same.position.x.abs() < 1e-3);
    // Translation is constrained to the grabbed axis: Y and Z never move.
    let moved = r.gizmo_drag_to(180.0, 110.0).unwrap();
    assert_eq!(moved.position.y, 0.0);
    assert_eq!(moved.position.z, 0.0);
}

#[test]
fn gizmo_scale_and_rotate_are_identity_at_start() {
    crate::initialize_editor_registry();
    let mut r = ViewportRenderer::new(256, 256);
    node_at(&mut r, "n", Vec3::ZERO);
    r.set_selection(&["n".to_string()]);

    r.set_gizmo_tool(GizmoTool::Scale);
    assert!(r.begin_gizmo_drag(GizmoAxis::Y, 128.0, 128.0, identity_transform()));
    let scaled = r.gizmo_drag_to(128.0, 128.0).unwrap();
    assert!((scaled.scale.y - 1.0).abs() < 1e-3);
    r.end_gizmo_drag();

    r.set_gizmo_tool(GizmoTool::Rotate);
    assert!(r.begin_gizmo_drag(GizmoAxis::Z, 128.0, 128.0, identity_transform()));
    let rotated = r.gizmo_drag_to(128.0, 128.0).unwrap();
    assert!((rotated.rotation.w.abs() - 1.0).abs() < 1e-3);
}

#[test]
fn gizmo_axis_is_none_without_a_selection() {
    crate::initialize_editor_registry();
    let r = ViewportRenderer::new(256, 256);
    assert_eq!(r.gizmo_axis_at(128.0, 128.0), GizmoAxis::None);
}

#[test]
fn ground_grid_is_built_and_always_visible() {
    crate::initialize_editor_registry();
    let grid = build_grid_mesh(
        EDITOR_GRID_HALF_EXTENT,
        EDITOR_GRID_LINE_COUNT,
        EDITOR_GRID_LINE_THICKNESS,
    );
    let unit = cube_mesh();
    let bar_count = ((EDITOR_GRID_LINE_COUNT * 4 + 2) * EDITOR_GRID_BAR_PIECES) as usize;
    let axis_thickness = EDITOR_GRID_LINE_THICKNESS * EDITOR_GRID_AXIS_THICKNESS_MULTIPLIER;
    assert_eq!(grid.vertex_count(), bar_count * unit.vertex_count());
    assert_eq!(acacia_mesh::engine::colors(&grid).len(), grid.vertex_count());
    assert_eq!(grid.index_count(), bar_count * unit.index_count());
    assert_eq!(
        grid.bounds().min(),
        Vector3::new(-EDITOR_GRID_HALF_EXTENT, -axis_thickness, -EDITOR_GRID_HALF_EXTENT)
    );
    assert_eq!(
        grid.bounds().max(),
        Vector3::new(EDITOR_GRID_HALF_EXTENT, axis_thickness, EDITOR_GRID_HALF_EXTENT)
    );
    assert!(acacia_mesh::engine::colors(&grid).contains(&channels(EDITOR_GRID_MINOR_COLOR)));
    assert!(acacia_mesh::engine::colors(&grid).contains(&channels(EDITOR_GRID_X_AXIS_COLOR)));
    assert!(acacia_mesh::engine::colors(&grid).contains(&channels(EDITOR_GRID_Z_AXIS_COLOR)));

    let r = ViewportRenderer::new(64, 64);
    let carries_grid = r
        .app
        .world
        .get_component::<MeshFilter>(overlays(&r).grid)
        .and_then(|filter| acacia_render3d::engine::mesh_filter_handle(&filter).get())
        .is_some_and(|mesh| mesh.vertex_count() == grid.vertex_count());
    assert!(carries_grid, "grid entity should carry the grid mesh");
    assert!(draws_mesh(&r, overlays(&r).grid), "grid is always visible");
}

#[test]
fn grid_is_not_pickable() {
    crate::initialize_editor_registry();
    // With only the grid present (no selectable nodes), a center click hits
    // nothing — the grid overlay is excluded from picking.
    let r = ViewportRenderer::new(256, 256);
    assert_eq!(r.pick_node_at(128.0, 128.0), None);
}
