use super::*;
use acacia_core::Vector2;
use acacia_core::engine::ToGlam;
use acacia_editor_protocol::{EditorHostResponse, EditorHostValue};
use serde_json::{Value, json};

impl ShapeTools {
    fn request(&self, api: &str, arguments: Value) -> EditorHostResponse {
        let mut request = EditorHostRequest::new(api);
        for (name, value) in arguments.as_object().unwrap() {
            request = request.with_argument(name, EditorHostValue::from_json(value.clone()));
        }
        self.thread.handle().dispatch(request)
    }

    fn selected(&self) -> Value {
        let response = self.request(
            acacia_terrain2d_editor::routes::api::EDITOR_SESSION_TERRAIN2D_SHAPE_TOOL_GET_STATE,
            json!({}),
        );
        assert!(response.is_success(), "{response:?}");
        serde_json::to_value(response.value.unwrap()).unwrap()["selectedPoints"].clone()
    }
}

#[test]
fn shift_selection_moves_a_group_and_box_selection_replaces_it() {
    let _turn = managed_session_turn();
    let original = square();
    let tools = ShapeTools::new(&original, true);
    tools.activate();
    tools.click(original[0].position.to_glam());
    let shift = ToolModifiers {
        shift: true,
        ..Default::default()
    };
    tools.pointer_with_modifiers(WorldPointerPhase::Down, original[1].position.to_glam(), shift);
    tools.pointer_with_modifiers(WorldPointerPhase::Up, original[1].position.to_glam(), shift);
    assert_eq!(tools.selected(), json!([0, 1]));
    let delta = Vec2::new(0.1, 0.2);
    tools.pointer(WorldPointerPhase::Down, original[0].position.to_glam());
    tools.pointer(WorldPointerPhase::Move, original[0].position.to_glam() + delta);
    tools.pointer(WorldPointerPhase::Up, original[0].position.to_glam() + delta);
    for (actual, expected) in tools.points()[..2].iter().zip(&original[..2]) {
        assert!(
            actual
                .position
                .distance((expected.position.to_glam() + delta).to_script())
                < 0.0001
        );
    }
    // The session thread delivers the undo's editor events to the tool once
    // the undo's turn ends.
    assert!(tools.undo());
    tools.pointer(WorldPointerPhase::Down, Vec2::new(-1.1, 0.5));
    tools.pointer(WorldPointerPhase::Move, Vec2::new(1.1, 1.1));
    tools.pointer(WorldPointerPhase::Up, Vec2::new(1.1, 1.1));
    assert_eq!(tools.selected(), json!([2, 3]));
}

#[test]
fn continuous_tangent_drag_mirrors_direction_and_preserves_the_other_length() {
    let _turn = managed_session_turn();
    let mut original = square();
    original[0].mode = SplineTangentMode::Continuous;
    original[0].in_tangent = Vector2::new(-0.3, 0.0);
    original[0].out_tangent = Vector2::new(0.2, 0.0);
    let tools = ShapeTools::new(&original, true);
    tools.activate();
    tools.click(original[0].position.to_glam());
    let start = original[0].position + original[0].out_tangent;
    let end = original[0].position.to_glam() + Vec2::new(0.2, 0.2);
    tools.pointer(WorldPointerPhase::Down, start.to_glam());
    tools.pointer(WorldPointerPhase::Move, end);
    tools.pointer(WorldPointerPhase::Up, end);
    let point = tools.points()[0];
    assert!(point.out_tangent.distance(Vector2::new(0.2, 0.2)) < 0.0001);
    assert!((point.in_tangent.length() - 0.3).abs() < 0.0001);
    assert!(point.in_tangent.normalize().dot(point.out_tangent.normalize()) < -0.9999);
    assert!(tools.undo());
    assert_eq!(tools.points(), original);
}

#[test]
fn live_facade_edits_selected_metadata_in_one_undo_step_and_rejects_other_indices() {
    let _turn = managed_session_turn();
    let original = square();
    let tools = ShapeTools::new(&original, true);
    tools.activate();
    tools.click(original[1].position.to_glam());
    assert_eq!(tools.selected(), json!([1]));
    let point = SplinePoint2D {
        position: Vector2::new(0.5, -0.5),
        ..original[1]
    };
    let style = ShapePointStyle::default()
        .with_height(2.0)
        .with_sprite_variant(3)
        .with_corner(false);
    let rejected = tools.request(
        acacia_terrain2d_editor::routes::api::EDITOR_SESSION_TERRAIN2D_SHAPE_TOOL_SET_SELECTED_POINT,
        json!({"index": 0, "point": point, "style": style}),
    );
    assert!(!rejected.is_success());
    assert_eq!(tools.points(), original);
    let applied = tools.request(
        acacia_terrain2d_editor::routes::api::EDITOR_SESSION_TERRAIN2D_SHAPE_TOOL_SET_SELECTED_POINT,
        json!({"index": 1, "point": point, "style": style}),
    );
    assert!(applied.is_success(), "{applied:?}");
    assert_eq!(tools.points()[1], point);
    assert_eq!(tools.styles()[1], style);
    assert!(tools.undo());
    assert_eq!(tools.points(), original);
    assert_eq!(tools.styles()[1], ShapePointStyle::default());
    assert!(!tools.can_undo());
}

#[test]
fn transformed_point_drags_write_local_coordinates_and_draw_without_querying() {
    let _turn = managed_session_turn();
    let original = square();
    let tools = ShapeTools::new(&original, true);
    let node = tools.node.clone();
    assert!(tools.with(move |services| {
        services
            .session()
            .borrow_mut()
            .set_node_transform_2d(&node, [0.2, 0.1], 0.5, [-0.5, 0.7])
            .is_success()
    }));
    tools.activate();
    let transform = glam::Affine2::from_scale_angle_translation(Vec2::new(-0.5, 0.7), 0.5, Vec2::new(0.2, 0.1));
    let destination = original[0].position.to_glam() + Vec2::new(0.2, 0.1);
    tools.pointer(
        WorldPointerPhase::Down,
        transform.transform_point2(original[0].position.to_glam()),
    );
    tools.pointer(WorldPointerPhase::Move, transform.transform_point2(destination));
    tools.pointer(WorldPointerPhase::Up, transform.transform_point2(destination));
    assert!(tools.points()[0].position.distance(destination.to_script()) < 0.0001);
    assert!(
        !tools.with(|services| services.draw_extension_tool()),
        "drawing must not dispatch editor queries every frame"
    );
    let vertex_handles = tools
        .handles
        .lock()
        .unwrap()
        .iter()
        .filter(|handle| {
            matches!(
                handle.spec,
                ToolHandleKind::FreeMove2D {
                    size_px,
                    shape: GizmoMarkerShape::Square,
                    ..
                } if (size_px - 8.0).abs() < 1e-4
            )
        })
        .count();
    assert_eq!(vertex_handles, 4, "expected 4 declarative FreeMove2D vertex handles");
    assert!(
        !tools
            .shapes
            .lock()
            .unwrap()
            .iter()
            .any(|shape| matches!(shape, ToolShape::ScreenSquare { .. })),
        "vertices must be declared as ToolHandles, not ScreenSquare tool shapes"
    );
}

#[test]
fn open_creation_and_minimum_point_count() {
    let _turn = managed_session_turn();
    let points = [linear(Vec2::new(-0.75, 0.0)), linear(Vec2::new(0.75, 0.0))];
    let tools = ShapeTools::new(&points, false);
    tools.activate();
    tools.click(points[0].position.to_glam());
    tools.key("Delete");
    assert_eq!(tools.points(), points);
    tools
        .with(|services| services.execute_extension_command("menu:Create/2D/Terrain 2D (Open)"))
        .unwrap();
    let frame = tools.thread.handle().read();
    let created = frame.snapshot.nodes.iter().find(|node| node.id != tools.node).unwrap();
    let terrain = Terrain2D::decode_component(&created.components["Terrain2D"]).unwrap();
    assert!(!terrain.spline().closed());
    assert_eq!(terrain.spline().points().len(), 2);
    assert!(tools.undo());
    assert_eq!(tools.thread.handle().read().snapshot.nodes.len(), 1);
}

#[test]
fn point_drag_uses_the_world_viewport_snap_settings() {
    let _turn = managed_session_turn();
    let original = square();
    let tools = ShapeTools::new(&original, true);
    let response = tools.request(
        "Acacia.Editor.Window.Viewport.SnapSettings",
        json!({
            "id": "world", "value": {"enabled": true, "moveStep": 0.25, "rotateDegrees": 15.0, "scaleStep": 0.1}
        }),
    );
    assert!(response.is_success(), "{response:?}");
    tools.activate();
    tools.pointer(WorldPointerPhase::Down, original[0].position.to_glam());
    tools.pointer(WorldPointerPhase::Move, Vec2::new(-0.61, -0.36));
    tools.pointer(WorldPointerPhase::Up, Vec2::new(-0.61, -0.36));
    assert_eq!(tools.points()[0].position, Vector2::new(-0.5, -0.25));
    assert!(tools.undo());
    assert_eq!(tools.points(), original);
}

#[test]
fn inserted_point_drag_uses_the_world_viewport_snap_settings() {
    let _turn = managed_session_turn();
    let original = square();
    let tools = ShapeTools::new(&original, true);
    let response = tools.request(
        "Acacia.Editor.Window.Viewport.SnapSettings",
        json!({
            "id": "world", "value": {"enabled": true, "moveStep": 0.25, "rotateDegrees": 15.0, "scaleStep": 0.1}
        }),
    );
    assert!(response.is_success(), "{response:?}");
    tools.activate();
    let midpoint = Vec2::new(0.0, -0.75);
    tools.pointer(WorldPointerPhase::Down, midpoint);
    tools.pointer(WorldPointerPhase::Move, Vec2::new(0.13, -0.61));
    tools.pointer(WorldPointerPhase::Up, Vec2::new(0.13, -0.61));
    let points = tools.points();
    assert_eq!(points.len(), original.len() + 1);
    assert_eq!(points[1].position, Vector2::new(0.25, -0.5));
    assert!(tools.undo());
    assert_eq!(tools.points(), original);
}
