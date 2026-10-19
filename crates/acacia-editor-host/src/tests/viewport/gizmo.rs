use super::*;

/// Register a selectable world node at `pos` with the given node id.
pub(super) fn node_at(renderer: &mut ViewportRenderer, id: &str, pos: Vec3) -> Entity {
    let entity = renderer.app.world.spawn();
    renderer.app.world.add_component(entity, at(pos));
    renderer.entity_to_node.insert(entity, id.to_string());
    entity
}

pub(super) fn identity_transform() -> TransformValues {
    TransformValues {
        position: [0.0; 3],
        rotation: [0.0, 0.0, 0.0, 1.0],
        scale: [1.0; 3],
    }
}

#[test]
fn gizmo_drag_math_is_split_from_renderer_gizmo_module() {
    let gizmo_src = include_str!("../../viewport/gizmo.rs");
    let drag_src = include_str!("../../viewport/gizmo_drag.rs");

    for token in [
        "project_mouse_onto_axis",
        "project_mouse_onto_plane",
        "fn angle_in_plane",
    ] {
        assert!(drag_src.contains(token), "gizmo_drag must own `{token}`");
        assert!(
            !gizmo_src.contains(token),
            "renderer gizmo module must not own `{token}`"
        );
    }
    assert!(
        gizmo_src.contains("GizmoDrag::begin"),
        "renderer gizmo module should delegate drag creation"
    );
}

#[cfg(feature = "editor-package-acacia-rendering2d")]
#[test]
fn gizmo_2d_drawing_is_split_from_renderer_gizmo_module() {
    let gizmo_src = include_str!("../../viewport/gizmo.rs");
    let gizmo_2d_src = include_str!("../../viewport/gizmo_2d.rs");

    assert!(
        !gizmo_src.contains("pub(super) fn draw_2d_gizmo("),
        "renderer gizmo module must not own 2D overlay drawing"
    );
    assert!(
        gizmo_2d_src.contains("pub(super) fn draw_2d_gizmo("),
        "2D gizmo module must own 2D overlay drawing"
    );
    assert!(
        gizmo_2d_src.contains("EDITOR_GIZMO_2D_X"),
        "2D gizmo module must own 2D overlay colors"
    );
}

/// The 2D view draws the gizmo through the 2D editor camera, so grabbing and
/// dragging it has to go through that camera too: a click on the drawn X or
/// Y handle grabs it, and a drag moves the node by the world distance the
/// cursor covers along the grabbed axis.
#[cfg(feature = "editor-package-acacia-rendering2d")]
#[test]
fn editor_2d_gizmo_hit_tests_and_drags_with_the_2d_camera() {
    let mut r = ViewportRenderer::new(256, 256);
    let renderer =
        acacia_render2d::SpriteRenderer::new(loaded_sprite_2d(64.0, 100.0, Vec2::splat(0.5)));
    spawn_sprite_node(&mut r, "sprite", Vec2::ZERO, renderer);
    r.set_selection(Some("sprite".to_string()));
    r.configure_editor_camera_2d();
    let rect = r
        .editor_2d_view_rect()
        .expect("a selected sprite puts the scene view in 2D");

    // Where the 2D overlay draws the gizmo origin and its handles.
    let origin_x = f64::from((0.0 - rect.min.x) / rect.width() * r.width as f32);
    let origin_y = f64::from(rect.max.y / rect.height() * r.height as f32);
    let x_handle = (origin_x + 30.0, origin_y);
    let y_handle = (origin_x, origin_y - 30.0);
    assert_eq!(
        r.gizmo_axis_at(x_handle.0, x_handle.1),
        GizmoAxis::X,
        "a click on the drawn X handle grabs X"
    );
    assert_eq!(
        r.gizmo_axis_at(y_handle.0, y_handle.1),
        GizmoAxis::Y,
        "a click on the drawn Y handle grabs Y"
    );

    r.set_gizmo_tool(GizmoTool::Move);
    assert!(r.try_begin_gizmo_drag(x_handle.0, x_handle.1, identity_transform()));
    let moved = r
        .gizmo_drag_to(x_handle.0 + 40.0, x_handle.1 + 17.0)
        .expect("a drag is live");
    let world_per_pixel = rect.width() / r.width as f32;
    assert!(
        (moved.position[0] - 40.0 * world_per_pixel).abs() < 1e-4,
        "a 40 px drag along X moves the node {} world units, got {}",
        40.0 * world_per_pixel,
        moved.position[0]
    );
    assert_eq!(moved.position[1], 0.0, "an X drag never moves Y");
    assert_eq!(moved.position[2], 0.0, "an X drag never moves Z");
}

/// The rotate tool draws a ring around the node in the 2D view, the handle a
/// flat view turns a node about Z with: a press on the ring grabs Z, and a
/// drag around it turns the node by the angle the cursor sweeps.
#[cfg(feature = "editor-package-acacia-rendering2d")]
#[test]
fn editor_2d_rotate_tool_draws_and_drags_a_ring_about_z() {
    let mut r = ViewportRenderer::new(256, 256);
    let renderer =
        acacia_render2d::SpriteRenderer::new(loaded_sprite_2d(64.0, 100.0, Vec2::splat(0.5)));
    spawn_sprite_node(&mut r, "sprite", Vec2::ZERO, renderer);
    r.set_selection(Some("sprite".to_string()));
    r.configure_editor_camera_2d();
    r.set_gizmo_tool(GizmoTool::Rotate);
    let rect = r
        .editor_2d_view_rect()
        .expect("a selected sprite puts the scene view in 2D");
    let origin_x = f64::from((0.0 - rect.min.x) / rect.width() * r.width as f32);
    let origin_y = f64::from(rect.max.y / rect.height() * r.height as f32);
    // A point on the ring half way between where the X and Y arrows point.
    let reach = 58.0 / std::f64::consts::SQRT_2;
    let on_ring = (origin_x + reach, origin_y - reach);

    let drawn = r.presentable_frame();
    r.set_gizmo_visible(false);
    let bare = r.presentable_frame();
    r.set_gizmo_visible(true);
    let near = |frame: &[u8]| {
        let mut pixels = Vec::new();
        for dy in -1..=1 {
            for dx in -1..=1 {
                let x = (on_ring.0.round() as i64 + dx) as usize;
                let y = (on_ring.1.round() as i64 + dy) as usize;
                let at = (y * r.width as usize + x) * 4;
                pixels.push(frame[at..at + 4].to_vec());
            }
        }
        pixels
    };
    assert_ne!(
        near(&drawn),
        near(&bare),
        "the rotate tool draws its ring around the node"
    );

    assert_eq!(
        r.gizmo_axis_at(on_ring.0, on_ring.1),
        GizmoAxis::Z,
        "a press on the ring grabs Z"
    );
    assert!(r.try_begin_gizmo_drag(on_ring.0, on_ring.1, identity_transform()));
    // A quarter turn on screen, counterclockwise from 45 degrees to 135.
    let turned = r
        .gizmo_drag_to(origin_x - reach, origin_y - reach)
        .expect("a drag is live");
    let (axis, angle) = Quat::from_array(turned.rotation).to_axis_angle();
    assert!(
        axis.z > 0.999 && (angle - std::f32::consts::FRAC_PI_2).abs() < 1e-3,
        "a quarter turn around the ring turns the node a quarter about +Z, got {axis:?} {angle}"
    );
    assert_eq!(turned.position, [0.0; 3], "a rotation never moves the node");
}

#[cfg(feature = "editor-package-acacia-rendering2d")]
#[test]
fn picking2d_geometry_is_split_from_picker_orchestration() {
    let picking_src = include_str!("../../viewport/picking2d.rs");
    let geometry_src = include_str!("../../viewport/picking2d_geometry.rs");

    assert!(
        !picking_src.contains("pub(super) fn world_to_cell("),
        "2D picker orchestration must not own tilemap world-to-cell geometry"
    );
    assert!(
        geometry_src.contains("pub(super) fn world_to_cell("),
        "2D picking geometry module must own tilemap world-to-cell geometry"
    );
    assert!(
        geometry_src.contains("pub(super) fn sprite_world_hit("),
        "2D picking geometry module must own sprite hit-test geometry"
    );
}

#[test]
fn gizmo_hidden_until_selection_then_follows_the_node() {
    let mut r = ViewportRenderer::new(256, 256);
    r.update_gizmo();
    for &e in &r.gizmo_axes {
        assert!(!draws_mesh(&r, e));
    }

    node_at(&mut r, "n", Vec3::new(2.0, 0.0, 0.0));
    r.set_selection(Some("n".to_string()));
    r.update_gizmo();
    for &e in &r.gizmo_axes {
        assert!(draws_mesh(&r, e));
    }
    // The X handle extends out along +X from the node it follows.
    let x_pos = r
        .app
        .world
        .get_component::<GlobalTransform3D>(r.gizmo_axes[0])
        .unwrap()
        .position;
    assert!(
        x_pos.x > 2.0,
        "X handle should sit past the node, got {x_pos:?}"
    );
}

/// A selected general node carries no transform of any kind, so the gizmo
/// draws nothing (no draw-at-origin), hit-tests/drags no-op, and frame-selected
/// returns false — the signal the shell uses to fall back to a dimensional
/// ancestor.
#[test]
fn general_node_draws_no_gizmo_and_frames_false() {
    let mut r = ViewportRenderer::new(256, 256);
    // A general-node entity is mapped for picking but has no transform.
    let entity = r.app.world.spawn();
    r.entity_to_node.insert(entity, "logic".to_string());
    r.set_selection(Some("logic".to_string()));

    r.update_gizmo();
    for &e in &r.gizmo_axes {
        assert!(
            !draws_mesh(&r, e),
            "the gizmo must not draw for a transform-less general node"
        );
    }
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
    let mut r = ViewportRenderer::new(256, 256);
    node_at(&mut r, "n", Vec3::new(2.0, 0.0, 0.0));
    r.set_selection(Some("n".to_string()));

    // Move tool (default): gizmo shows and the X handle is grabbable.
    r.update_gizmo();
    assert!(r.gizmo_visible);
    for &e in &r.gizmo_axes {
        assert!(draws_mesh(&r, e));
    }

    // Select tool: gizmo hides even with a live selection, and a grab where
    // the X handle was now misses (so the click falls through to picking).
    r.set_gizmo_visible(false);
    r.update_gizmo();
    assert!(!r.gizmo_visible);
    for &e in &r.gizmo_axes {
        assert!(!draws_mesh(&r, e));
    }
    assert!(
        !r.try_begin_gizmo_drag(128.0, 128.0, identity_transform()),
        "Select tool must not start a gizmo drag"
    );
}

#[test]
fn gizmo_move_drag_is_identity_at_start_and_axis_constrained() {
    let mut r = ViewportRenderer::new(256, 256);
    node_at(&mut r, "n", Vec3::ZERO);
    r.set_selection(Some("n".to_string()));
    r.set_gizmo_tool(GizmoTool::Move);

    assert!(r.begin_gizmo_drag(GizmoAxis::X, 128.0, 128.0, identity_transform()));
    // Dragging back to the start pixel reproduces the start transform.
    let same = r.gizmo_drag_to(128.0, 128.0).unwrap();
    assert!(same.position[0].abs() < 1e-3);
    // Translation is constrained to the grabbed axis: Y and Z never move.
    let moved = r.gizmo_drag_to(180.0, 110.0).unwrap();
    assert_eq!(moved.position[1], 0.0);
    assert_eq!(moved.position[2], 0.0);
}

#[test]
fn gizmo_scale_and_rotate_are_identity_at_start() {
    let mut r = ViewportRenderer::new(256, 256);
    node_at(&mut r, "n", Vec3::ZERO);
    r.set_selection(Some("n".to_string()));

    r.set_gizmo_tool(GizmoTool::Scale);
    assert!(r.begin_gizmo_drag(GizmoAxis::Y, 128.0, 128.0, identity_transform()));
    let scaled = r.gizmo_drag_to(128.0, 128.0).unwrap();
    assert!((scaled.scale[1] - 1.0).abs() < 1e-3);
    r.end_gizmo_drag();

    r.set_gizmo_tool(GizmoTool::Rotate);
    assert!(r.begin_gizmo_drag(GizmoAxis::Z, 128.0, 128.0, identity_transform()));
    let rotated = r.gizmo_drag_to(128.0, 128.0).unwrap();
    assert!((rotated.rotation[3].abs() - 1.0).abs() < 1e-3);
}

#[test]
fn gizmo_axis_is_none_without_a_selection() {
    let r = ViewportRenderer::new(256, 256);
    assert_eq!(r.gizmo_axis_at(128.0, 128.0), GizmoAxis::None);
}

#[test]
fn ground_grid_is_built_and_always_visible() {
    let grid = build_grid_mesh(
        EDITOR_GRID_HALF_EXTENT,
        EDITOR_GRID_LINE_COUNT,
        EDITOR_GRID_LINE_THICKNESS,
    );
    let unit = cube_mesh();
    let bar_count = (EDITOR_GRID_LINE_COUNT * 4 + 2) as usize;
    let axis_thickness = EDITOR_GRID_LINE_THICKNESS * EDITOR_GRID_AXIS_THICKNESS_MULTIPLIER;
    assert_eq!(grid.positions.len(), bar_count * unit.positions.len());
    assert_eq!(grid.colors.len(), grid.positions.len());
    assert_eq!(grid.indices.len(), bar_count * unit.indices.len());
    assert_eq!(
        grid.bounds.min,
        [
            -EDITOR_GRID_HALF_EXTENT,
            -axis_thickness,
            -EDITOR_GRID_HALF_EXTENT
        ]
    );
    assert_eq!(
        grid.bounds.max,
        [
            EDITOR_GRID_HALF_EXTENT,
            axis_thickness,
            EDITOR_GRID_HALF_EXTENT
        ]
    );
    assert!(grid.colors.contains(&EDITOR_GRID_MINOR_COLOR));
    assert!(grid.colors.contains(&EDITOR_GRID_X_AXIS_COLOR));
    assert!(grid.colors.contains(&EDITOR_GRID_Z_AXIS_COLOR));

    let r = ViewportRenderer::new(64, 64);
    let carries_grid = r
        .app
        .world
        .get_component::<MeshFilter3D>(r.grid_entity)
        .and_then(|filter| filter.mesh.get())
        .is_some_and(|mesh| mesh.positions.len() == grid.positions.len());
    assert!(carries_grid, "grid entity should carry the grid mesh");
    assert!(draws_mesh(&r, r.grid_entity), "grid is always visible");
}

#[test]
fn grid_is_not_pickable() {
    // With only the grid present (no selectable nodes), a center click hits
    // nothing — the grid overlay is excluded from picking.
    let r = ViewportRenderer::new(256, 256);
    assert_eq!(r.pick_node_at(128.0, 128.0), None);
}
