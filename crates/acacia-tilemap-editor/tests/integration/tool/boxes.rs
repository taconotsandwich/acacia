use super::*;
use acacia_editor_host::viewport_contract::ToolShape;

impl TileTools {
    fn box_mode(&self, mode: u8, axis: CellAxis, level: i32) {
        let mut state = self.brush(None);
        state["mode"] = json!(mode);
        state["orientation"] = json!(17);
        state["floorAxis"] = json!(axis as u8);
        state["floorLevel"] = json!(level);
        assert_eq!(self.brush(Some(state))["mode"], mode);
    }

    fn floor_pointer(&self, phase: ToolPointerPhase, at: [f32; 3], axis: usize) -> ToolResponse {
        let mut origin = at;
        origin[axis] += 10.0;
        let mut direction = [0.0; 3];
        direction[axis] = -1.0;
        self.pointer_ray(phase, origin, direction, ToolPointerButton::Primary)
    }

    fn axis_pointer(&self, phase: ToolPointerPhase, cell_center: [f32; 3]) {
        let direction = [1.0, -1.0, -1.0];
        let origin = std::array::from_fn(|axis| cell_center[axis] - 10.0 * direction[axis]);
        self.pointer_input(&ToolPointer {
            phase,
            button: ToolPointerButton::Primary,
            modifiers: ToolModifiers {
                shift: true,
                ..Default::default()
            },
            position: [32.0, 64.0],
            ray_origin: origin,
            ray_direction: direction,
            view_projection: Mat4::IDENTITY.to_cols_array(),
            view_size: [256.0; 2],
        });
    }

    fn data_bytes(&self) -> Vec<u8> {
        let id = self.data_id();
        let snapshot = self.services.session().borrow().snapshot();
        let path = &snapshot
            .assets
            .iter()
            .find(|asset| asset.id == id)
            .unwrap()
            .path;
        std::fs::read(self.project.join(path)).unwrap()
    }

    fn seed_rectangle(&self, min: [i32; 2], max: [i32; 2]) {
        let at = |x: i32, z: i32| [x as f32 + 0.25, 0.0, z as f32 + 0.25];
        self.floor_pointer(ToolPointerPhase::Down, at(min[0], min[1]), 1);
        for z in min[1]..=max[1] {
            for x in min[0]..=max[0] {
                self.floor_pointer(ToolPointerPhase::Drag, at(x, z), 1);
            }
        }
        self.floor_pointer(ToolPointerPhase::Up, at(max[0], max[1]), 1);
        let data = self.data();
        assert_eq!(
            data.used_cell_count(),
            ((max[0] - min[0] + 1) * (max[1] - min[1] + 1)) as usize
        );
        for z in min[1]..=max[1] {
            for x in min[0]..=max[0] {
                assert_eq!(data.get_tile(IVec3::new(x, 0, z)).tile_id(), Some(7));
            }
        }
        self.history("Acacia.Editor.Undo.EditorUndo.Clear");
    }

    fn box_drag(&self, start: [f32; 3], end: [f32; 3]) {
        assert_eq!(
            self.floor_pointer(ToolPointerPhase::Down, start, 1),
            ToolResponse::Captured
        );
        self.floor_pointer(ToolPointerPhase::Drag, end, 1);
    }
}

#[test]
fn box_fill_writes_every_cell_of_the_rectangle_once_on_release_and_undo_restores_it() {
    let _lock = MANAGED_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let tools = TileTools::new(true);
    tools.box_mode(3, CellAxis::PositiveY, 0);
    let before = tools.data_bytes();
    tools.box_drag([-1.75, 0.0, -0.75], [1.25, 0.0, 2.25]);
    assert_eq!(
        tools.data_bytes(),
        before,
        "preview must not write the asset"
    );
    assert!(!tools.services.session().borrow().snapshot().can_undo);
    tools.floor_pointer(ToolPointerPhase::Up, [1.25, 0.0, 2.25], 1);
    let filled = tools.data_bytes();
    let data = tools.data();
    assert_eq!(data.used_cell_count(), 16);
    for z in -1..=2 {
        for x in -2..=1 {
            let cell = data.get_tile(IVec3::new(x, 0, z));
            assert_eq!(cell.tile_id(), Some(7));
            assert_eq!(cell.orientation(), CellOrientation::new(17).unwrap());
        }
    }
    tools.history("Acacia.Editor.Undo.EditorUndo.Undo");
    assert_eq!(tools.data_bytes(), before);
    assert!(
        !tools.services.session().borrow().snapshot().can_undo,
        "one journal/undo step"
    );
    tools.history("Acacia.Editor.Undo.EditorUndo.Redo");
    assert_eq!(tools.data_bytes(), filled);
}

#[test]
fn box_erase_clears_only_the_floor_rectangle_and_undo_restores_its_cells() {
    let _lock = MANAGED_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let tools = TileTools::new(true);
    tools.seed_rectangle([-2, -1], [1, 2]);
    let before = tools.data_bytes();
    tools.box_mode(4, CellAxis::PositiveY, 0);
    tools.history("Acacia.Editor.Undo.EditorUndo.Clear");
    tools.box_drag([0.25, 0.0, 1.25], [-0.75, 0.0, 0.25]);
    assert_eq!(tools.data_bytes(), before);
    tools.floor_pointer(ToolPointerPhase::Up, [-0.75, 0.0, 0.25], 1);
    let data = tools.data();
    assert_eq!(data.used_cell_count(), 12);
    for z in -1..=2 {
        for x in -2..=1 {
            let expected = if (-1..=0).contains(&x) && (0..=1).contains(&z) {
                None
            } else {
                Some(7)
            };
            assert_eq!(data.get_tile(IVec3::new(x, 0, z)).tile_id(), expected);
        }
    }
    tools.history("Acacia.Editor.Undo.EditorUndo.Undo");
    assert_eq!(tools.data_bytes(), before);
    assert!(!tools.services.session().borrow().snapshot().can_undo);
}

#[test]
fn shift_drag_extends_the_existing_rectangle_along_each_selected_floor_axis() {
    let _lock = MANAGED_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    for (axis, floor) in [
        (0, CellAxis::NegativeX),
        (1, CellAxis::PositiveY),
        (2, CellAxis::NegativeZ),
    ] {
        let tools = TileTools::new(true);
        tools.box_mode(3, floor, -1);
        let mut start = [0.25; 3];
        start[axis] = -1.0;
        let mut end = [1.25; 3];
        end[axis] = -1.0;
        assert_eq!(
            tools.floor_pointer(ToolPointerPhase::Down, start, axis),
            ToolResponse::Captured
        );
        tools.floor_pointer(ToolPointerPhase::Drag, end, axis);
        let mut extended = [1.5; 3];
        extended[axis] = -2.5;
        tools.axis_pointer(ToolPointerPhase::Drag, extended);
        assert_eq!(tools.data().used_cell_count(), 0);
        if axis == 1 {
            tools.floor_pointer(ToolPointerPhase::Up, end, axis);
        } else {
            tools.axis_pointer(ToolPointerPhase::Up, extended);
        }
        let data = tools.data();
        assert_eq!(
            data.used_cell_count(),
            12,
            "2x2 rectangle extended through three levels, axis {axis}"
        );
        for depth in -3..=-1 {
            for a in 0..=1 {
                for b in 0..=1 {
                    let mut cell = IVec3::ZERO;
                    cell[axis] = depth;
                    cell[(axis + 1) % 3] = a;
                    cell[(axis + 2) % 3] = b;
                    assert_eq!(data.get_tile(cell).tile_id(), Some(7));
                }
            }
        }
        tools.history("Acacia.Editor.Undo.EditorUndo.Undo");
        assert_eq!(tools.data().used_cell_count(), 0);
        assert!(!tools.services.session().borrow().snapshot().can_undo);
    }
}

#[test]
fn box_previews_switch_from_64_meshes_to_bounded_wire_geometry_without_enumerating_cells() {
    let _lock = MANAGED_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let tools = TileTools::new(true);
    tools.box_mode(3, CellAxis::PositiveY, 0);
    tools.box_drag([0.25, 0.0, 0.25], [63.25, 0.0, 0.25]);
    tools.services.draw_extension_tool();
    let meshes = |shapes: &[ToolShape]| {
        shapes
            .iter()
            .filter(|shape| matches!(shape, ToolShape::Mesh { .. }))
            .count()
    };
    assert_eq!(meshes(&tools.services.extension_tool_shapes()), 64);
    for end in [[64.25, 0.0, 0.25], [100_000.25, 0.0, 100_000.25]] {
        tools.floor_pointer(ToolPointerPhase::Drag, end, 1);
        tools.services.draw_extension_tool();
        let shapes = tools.services.extension_tool_shapes();
        assert_eq!(meshes(&shapes), 0);
        assert!(
            shapes.len() <= 90,
            "preview work stays bounded above64: {} shapes",
            shapes.len()
        );
        let max = [end[0].floor() + 1.0, 1.0, end[2].floor() + 1.0];
        assert!(shapes.iter().any(|shape| matches!(shape, ToolShape::Line { from, to, .. } if *from == max || *to == max)), "wire geometry reaches the inclusive rectangle's outer corner");
    }
    tools
        .services
        .extension_tool_key("Escape", true, ToolModifiers::default());
    assert_eq!(tools.data().used_cell_count(), 0);
    assert!(!tools.services.session().borrow().snapshot().can_undo);
}

#[test]
fn box_escape_and_deactivation_cancel_both_modes_without_writes_or_undo() {
    let _lock = MANAGED_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    for mode in [3, 4] {
        let tools = TileTools::new(true);
        if mode == 4 {
            tools.seed_rectangle([0, 0], [5, 3]);
        }
        tools.box_mode(mode, CellAxis::PositiveY, 0);
        let before = tools.data_bytes();
        tools.box_drag([0.25, 0.0, 0.25], [5.25, 0.0, 3.25]);
        tools
            .services
            .extension_tool_key("Escape", true, ToolModifiers::default());
        tools.floor_pointer(ToolPointerPhase::Up, [5.25, 0.0, 3.25], 1);
        assert_eq!(tools.data_bytes(), before);
        assert!(!tools.services.session().borrow().snapshot().can_undo);
        tools.box_drag([0.25, 0.0, 0.25], [5.25, 0.0, 3.25]);
        tools.services.escape_world_view();
        tools.services.sync_active_tool();
        assert_eq!(tools.data_bytes(), before);
        assert!(!tools.services.session().borrow().snapshot().can_undo);
    }
}

#[test]
fn box_mode_keys_route_to_the_shared_brush_and_missing_data_undoes_with_the_fill() {
    let _lock = MANAGED_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let tools = TileTools::new(false);
    tools
        .services
        .extension_tool_key("Digit4", true, ToolModifiers::default());
    assert_eq!(tools.brush(None)["mode"], 3);
    tools.box_drag([0.25, 0.0, 0.25], [2.25, 0.0, 1.25]);
    assert_eq!(tools.data_id(), AssetId::NIL.to_string());
    tools.floor_pointer(ToolPointerPhase::Up, [2.25, 0.0, 1.25], 1);
    assert_eq!(tools.data().used_cell_count(), 6);
    tools.history("Acacia.Editor.Undo.EditorUndo.Undo");
    assert_eq!(tools.data_id(), AssetId::NIL.to_string());
    assert!(!tools.services.session().borrow().snapshot().can_undo);
    tools
        .services
        .extension_tool_key("Digit5", true, ToolModifiers::default());
    assert_eq!(tools.brush(None)["mode"], 4);
}

#[test]
fn transformed_box_axis_extension_keeps_local_cells_under_rotation_and_nonuniform_scale() {
    let _lock = MANAGED_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let tools = TileTools::new(true);
    let rotation = glam::Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
    let matrix = Mat4::from_scale_rotation_translation(
        glam::Vec3::new(2.0, 3.0, 4.0),
        rotation,
        glam::Vec3::new(10.0, 20.0, 30.0),
    );
    dispatch(
        &mut tools.services.session().borrow_mut(),
        "Acacia.Editor.World.WorldNodes.SetTransform3D",
        json!({
            "node": tools.node,
            "transform": {"position": [10.0,20.0,30.0], "rotation": rotation.to_array(), "scale": [2.0,3.0,4.0]}
        }),
    );
    tools.history("Acacia.Editor.Undo.EditorUndo.Clear");
    tools.box_mode(3, CellAxis::PositiveY, 0);
    let pointer = |phase, origin: [f32; 3], direction: [f32; 3], shift| {
        tools.pointer_input(&ToolPointer {
            phase,
            button: ToolPointerButton::Primary,
            modifiers: ToolModifiers {
                shift,
                ..Default::default()
            },
            position: [32.0, 64.0],
            ray_origin: matrix.transform_point3(origin.into()).to_array(),
            ray_direction: matrix.transform_vector3(direction.into()).to_array(),
            view_projection: Mat4::IDENTITY.to_cols_array(),
            view_size: [256.0; 2],
        })
    };
    assert_eq!(
        pointer(
            ToolPointerPhase::Down,
            [0.25, 10.0, 0.25],
            [0.0, -1.0, 0.0],
            false
        ),
        ToolResponse::Captured
    );
    pointer(
        ToolPointerPhase::Drag,
        [1.25, 10.0, 1.25],
        [0.0, -1.0, 0.0],
        false,
    );
    pointer(
        ToolPointerPhase::Drag,
        [-8.5, 12.5, 11.5],
        [1.0, -1.0, -1.0],
        true,
    );
    assert_eq!(tools.data().used_cell_count(), 0);
    pointer(
        ToolPointerPhase::Up,
        [-8.5, 12.5, 11.5],
        [1.0, -1.0, -1.0],
        true,
    );
    let data = tools.data();
    assert_eq!(data.used_cell_count(), 12);
    for y in 0..=2 {
        for z in 0..=1 {
            for x in 0..=1 {
                assert_eq!(data.get_tile(IVec3::new(x, y, z)).tile_id(), Some(7));
            }
        }
    }
    tools.history("Acacia.Editor.Undo.EditorUndo.Undo");
    assert_eq!(tools.data().used_cell_count(), 0);
    assert!(!tools.services.session().borrow().snapshot().can_undo);
}

fn signed_boundary_target(cell: i32, origin: f32, direction: f32) {
    let tools = TileTools::new(true);
    let mut data = TileData3D::new();
    data.set_tile(
        IVec3::new(cell, 0, 0),
        acacia_tilemap::tilemap3d::TileCell3D::new(7, CellOrientation::IDENTITY),
    )
    .unwrap();
    let ray_origin = [origin, 0.25, 0.25];
    let ray_direction = [direction, 0.0, 0.0];
    let hit = data
        .raycast(
            ray_origin.into(),
            ray_direction.into(),
            glam::Vec3::ONE,
            f32::INFINITY,
        )
        .expect("canonical raycast must reach the real signed-boundary cell");
    assert_eq!(hit.cell, IVec3::new(cell, 0, 0));
    assert_eq!(hit.normal, IVec3::new(-(direction as i32), 0, 0));
    dispatch(
        &mut tools.services.session().borrow_mut(),
        "Acacia.Editor.Assets.EditorAssets.WriteBytes",
        json!({
            "path": "assets/cells.acaciadata", "bytes": BASE64.encode(data.to_source().unwrap().as_bytes()), "undoLabel": "Seed boundary"
        }),
    );
    tools.history("Acacia.Editor.Undo.EditorUndo.Clear");
    assert_eq!(tools.data().used_cell_count(), 1);
    let before = tools.data_bytes();
    for mode in [0, 3] {
        tools.box_mode(mode, CellAxis::PositiveY, 0);
        assert_eq!(
            tools.pointer_ray(
                ToolPointerPhase::Down,
                ray_origin,
                ray_direction,
                ToolPointerButton::Primary
            ),
            ToolResponse::Ignored,
            "an adjacent cell without representable one-cell bounds must not capture, mode {mode}"
        );
        tools.services.draw_extension_tool();
        assert!(
            tools.services.extension_tool_shapes().is_empty(),
            "invalid target must not reach cursor bounds drawing"
        );
        tools.pointer_ray(
            ToolPointerPhase::Up,
            ray_origin,
            ray_direction,
            ToolPointerButton::Primary,
        );
        assert_eq!(tools.data_bytes(), before);
        assert!(!tools.services.session().borrow().snapshot().can_undo);
    }
    tools.box_mode(4, CellAxis::PositiveY, 0);
    assert_eq!(
        tools.pointer_ray(
            ToolPointerPhase::Down,
            ray_origin,
            ray_direction,
            ToolPointerButton::Primary
        ),
        ToolResponse::Captured,
        "the representable hit cell remains usable for box erase"
    );
    tools.services.draw_extension_tool();
    assert!(!tools.services.extension_tool_shapes().is_empty());
    tools
        .services
        .extension_tool_key("Escape", true, ToolModifiers::default());
    tools.pointer_ray(
        ToolPointerPhase::Up,
        ray_origin,
        ray_direction,
        ToolPointerButton::Primary,
    );
    assert_eq!(tools.data_bytes(), before);
    assert!(!tools.services.session().borrow().snapshot().can_undo);
}

#[test]
fn signed_boundary_target_rejects_positive_exclusive_max_without_capture_or_write() {
    let _lock = MANAGED_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    signed_boundary_target(i32::MAX - 1, 2_147_483_904.0, -1.0);
}

#[test]
fn signed_boundary_target_rejects_negative_neighbor_overflow_without_capture_or_write() {
    let _lock = MANAGED_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    signed_boundary_target(i32::MIN, -2_147_483_904.0, 1.0);
}
