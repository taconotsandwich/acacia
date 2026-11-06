use super::*;
use acacia_editor_protocol::{EditorHostRequest, EditorHostValue};
use serde_json::{Value, json};

impl ShapeTools {
    fn request(&self, api: &str, arguments: Value) -> acacia_editor_protocol::EditorHostResponse {
        let mut request = EditorHostRequest::new(api);
        for (name, value) in arguments.as_object().unwrap() {
            request = request.with_argument(name, EditorHostValue::from_json(value.clone()));
        }
        let _scope = self.services.extension_scope();
        self.services.dispatch(
            &acacia_editor::host::EditorHost::new(),
            crate::render_coordinator::tick::EditorSurfaceMetrics {
                world: None,
                asset_preview: None,
                game_view: None,
            },
            &request,
        )
    }

    fn selected(&self) -> Value {
        let response = self.request(
            acacia_editor_protocol::routes::api::TERRAIN2D_SHAPE_TOOL_GET_STATE,
            json!({}),
        );
        assert!(response.is_success(), "{response:?}");
        serde_json::to_value(response.value.unwrap()).unwrap()["selectedPoints"].clone()
    }
}

#[test]
fn shift_selection_moves_a_group_and_box_selection_replaces_it() {
    let _lock = MANAGED_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let original = square();
    let tools = ShapeTools::new(&original, false);
    tools.activate();
    tools.click(original[0].position);
    let shift = ToolModifiers {
        shift: true,
        ..Default::default()
    };
    tools.pointer_with_modifiers(WorldPointerPhase::Down, original[1].position, shift);
    tools.pointer_with_modifiers(WorldPointerPhase::Up, original[1].position, shift);
    assert_eq!(tools.selected(), json!([0, 1]));
    let delta = Vec2::new(0.1, 0.2);
    tools.pointer(WorldPointerPhase::Down, original[0].position);
    tools.pointer(WorldPointerPhase::Move, original[0].position + delta);
    tools.pointer(WorldPointerPhase::Up, original[0].position + delta);
    for (actual, expected) in tools.points()[..2].iter().zip(&original[..2]) {
        assert!(actual.position.distance(expected.position + delta) < 0.0001);
    }
    assert!(tools.services.session().borrow_mut().undo().is_success());
    tools.services.deliver_pending_editor_events();
    tools.pointer(WorldPointerPhase::Down, Vec2::new(-1.1, 0.5));
    tools.pointer(WorldPointerPhase::Move, Vec2::new(1.1, 1.1));
    tools.pointer(WorldPointerPhase::Up, Vec2::new(1.1, 1.1));
    assert_eq!(tools.selected(), json!([2, 3]));
}

#[test]
fn continuous_tangent_drag_mirrors_direction_and_preserves_the_other_length() {
    let _lock = MANAGED_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let mut original = square();
    original[0].mode = ShapeTangentMode::Continuous;
    original[0].left_tangent = Vec2::new(-0.3, 0.0);
    original[0].right_tangent = Vec2::new(0.2, 0.0);
    let tools = ShapeTools::new(&original, false);
    tools.activate();
    tools.click(original[0].position);
    let start = original[0].position + original[0].right_tangent;
    let end = original[0].position + Vec2::new(0.2, 0.2);
    tools.pointer(WorldPointerPhase::Down, start);
    tools.pointer(WorldPointerPhase::Move, end);
    tools.pointer(WorldPointerPhase::Up, end);
    let point = tools.points()[0];
    assert!(point.right_tangent.distance(Vec2::new(0.2, 0.2)) < 0.0001);
    assert!((point.left_tangent.length() - 0.3).abs() < 0.0001);
    assert!(
        point
            .left_tangent
            .normalize()
            .dot(point.right_tangent.normalize())
            < -0.9999
    );
    assert!(tools.services.session().borrow_mut().undo().is_success());
    assert_eq!(tools.points(), original);
}

#[test]
fn live_facade_edits_selected_metadata_in_one_undo_step_and_rejects_other_indices() {
    let _lock = MANAGED_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let original = square();
    let tools = ShapeTools::new(&original, false);
    tools.activate();
    tools.click(original[1].position);
    assert_eq!(tools.selected(), json!([1]));
    let point = ShapePoint {
        height: 2.0,
        sprite_variant: 3,
        corner: false,
        ..original[1]
    };
    let rejected = tools.request(
        acacia_editor_protocol::routes::api::TERRAIN2D_SHAPE_TOOL_SET_SELECTED_POINT,
        json!({"index": 0, "point": point}),
    );
    assert!(!rejected.is_success());
    assert_eq!(tools.points(), original);
    let applied = tools.request(
        acacia_editor_protocol::routes::api::TERRAIN2D_SHAPE_TOOL_SET_SELECTED_POINT,
        json!({"index": 1, "point": point}),
    );
    assert!(applied.is_success(), "{applied:?}");
    assert_eq!(tools.points()[1], point);
    assert!(tools.services.session().borrow_mut().undo().is_success());
    assert_eq!(tools.points(), original);
    assert!(!tools.services.session().borrow().snapshot().can_undo);
}

#[test]
fn transformed_point_drags_write_local_coordinates_and_draw_without_querying() {
    let _lock = MANAGED_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let original = square();
    let tools = ShapeTools::new(&original, false);
    assert!(
        tools
            .services
            .session()
            .borrow_mut()
            .set_node_transform_2d(&tools.node, [0.2, 0.1], 0.5, [-0.5, 0.7])
            .is_success()
    );
    tools.activate();
    let transform =
        glam::Affine2::from_scale_angle_translation(Vec2::new(-0.5, 0.7), 0.5, Vec2::new(0.2, 0.1));
    let destination = original[0].position + Vec2::new(0.2, 0.1);
    tools.pointer(
        WorldPointerPhase::Down,
        transform.transform_point2(original[0].position),
    );
    tools.pointer(
        WorldPointerPhase::Move,
        transform.transform_point2(destination),
    );
    tools.pointer(
        WorldPointerPhase::Up,
        transform.transform_point2(destination),
    );
    assert!(tools.points()[0].position.distance(destination) < 0.0001);
    assert!(
        !tools.services.draw_extension_tool(),
        "drawing must not dispatch editor queries every frame"
    );
    assert!(
        tools
            .services
            .extension_tool_shapes()
            .iter()
            .any(|shape| matches!(shape,
        crate::viewport_contract::ToolShape::ScreenSquare { pixels, .. } if *pixels == 8.0))
    );
}

#[test]
fn open_creation_and_minimum_point_count() {
    let _lock = MANAGED_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let points = [
        ShapePoint::linear(Vec2::new(-0.75, 0.0)),
        ShapePoint::linear(Vec2::new(0.75, 0.0)),
    ];
    let tools = ShapeTools::new(&points, true);
    tools.activate();
    tools.click(points[0].position);
    tools.key("Delete");
    assert_eq!(tools.points(), points);
    tools
        .services
        .execute_extension_command("menu:Create/2D/Terrain 2D (Open)")
        .unwrap();
    let snapshot = tools.services.session().borrow().snapshot();
    let created = snapshot
        .nodes
        .iter()
        .find(|node| node.id != tools.node)
        .unwrap();
    let terrain = Terrain2D::decode_component(&created.components["Terrain2D"]).unwrap();
    assert!(terrain.is_open_ended);
    assert_eq!(terrain.points().len(), 2);
    assert!(tools.services.session().borrow_mut().undo().is_success());
    assert_eq!(tools.services.session().borrow().snapshot().nodes.len(), 1);
}

#[test]
fn point_drag_uses_the_world_viewport_snap_settings() {
    let _lock = MANAGED_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let original = square();
    let tools = ShapeTools::new(&original, false);
    let response = tools.request("Acacia.Editor.Viewports.Viewport.SnapSettings", json!({
        "id": "world", "value": {"enabled": true, "moveStep": 0.25, "rotateDegrees": 15.0, "scaleStep": 0.1}
    }));
    assert!(response.is_success(), "{response:?}");
    tools.activate();
    tools.pointer(WorldPointerPhase::Down, original[0].position);
    tools.pointer(WorldPointerPhase::Move, Vec2::new(-0.61, -0.36));
    tools.pointer(WorldPointerPhase::Up, Vec2::new(-0.61, -0.36));
    assert_eq!(tools.points()[0].position, Vec2::new(-0.5, -0.25));
    assert!(tools.services.session().borrow_mut().undo().is_success());
    assert_eq!(tools.points(), original);
}
