use crate::{
    EditorContext, EditorPluginSession, EditorTool, GizmoMarkerShape, ToolDrawContext, ToolDrawError, ToolDrawOutput,
    ToolHandle, ToolHandleEvent, ToolHandlePhase, ToolHandleValue, ToolModifiers, editor_tool, json,
};
use std::{cell::RefCell, rc::Rc};

#[derive(Default)]
struct HandleEchoTool;

#[editor_tool("fixture.handles", name = "Handles", icon = "assets/icons/paint.png")]
impl EditorTool for HandleEchoTool {
    fn on_handle(&mut self, event: &ToolHandleEvent) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        EditorContext::current()?.invoke("fixture.handle", serde_json::to_value(event)?)?;
        Ok(())
    }

    fn on_draw(&mut self, draw: &mut ToolDrawContext) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        draw.handle(ToolHandle::free_move_2d(1, [1.0, 2.0]).with_label("Move 2D"))?;
        draw.handle(ToolHandle::position(2, [0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]))?;
        draw.handle(ToolHandle::button_3d(3, [2.0, 0.0, 0.0], 12.0, GizmoMarkerShape::Dot))?;
        Ok(())
    }
}

#[test]
fn tool_draw_context_validates_handles_rejects_duplicate_ids_and_routes_handle_events() {
    let view = json!({
        "viewProjection": glam::Mat4::IDENTITY.to_cols_array(),
        "size": [800.0, 600.0],
    });
    let mut ctx = ToolDrawContext::new(&view).unwrap();
    ctx.handle(ToolHandle::free_move_2d(10, [0.0, 0.0])).unwrap();
    let dup = ctx
        .handle(ToolHandle::button_2d(10, [1.0, 1.0], 10.0, GizmoMarkerShape::Dot))
        .unwrap_err();
    assert_eq!(dup, ToolDrawError::DuplicateHandleId { id: 10 });
    assert!(dup.to_string().contains("10"), "{dup}");
    assert!(matches!(
        ctx.handle(ToolHandle::free_move_3d(11, [f32::NAN, 0.0, 0.0])),
        Err(ToolDrawError::InvalidHandle(_))
    ));
    assert!(matches!(
        ctx.handle(ToolHandle::axis_slider(12, [0.0; 3], [0.0; 3])),
        Err(ToolDrawError::InvalidHandle(_))
    ));

    let seen = Rc::new(RefCell::new(Vec::new()));
    let record = Rc::clone(&seen);
    let session = EditorPluginSession::new(move |route, arguments| {
        if route == "fixture.handle" {
            record.borrow_mut().push(arguments);
        }
        Ok(json!(null))
    });
    assert!(session.enable_tools().is_empty());
    assert_eq!(session.call("activateTool", &json!("fixture.handles")).unwrap(), true);

    let drawn: ToolDrawOutput = serde_json::from_value(session.call("drawTool", &view).unwrap()).unwrap();
    assert_eq!(drawn.handles.len(), 3);
    assert_eq!(drawn.handles[0].id, 1);
    assert_eq!(drawn.handles[0].label.as_deref(), Some("Move 2D"));

    let event = ToolHandleEvent {
        id: 1,
        phase: ToolHandlePhase::Cancelled,
        value: ToolHandleValue::Position2D { value: [1.0, 2.0] },
        modifiers: ToolModifiers {
            shift: true,
            ..Default::default()
        },
    };
    session
        .call("toolHandle", &serde_json::to_value(event).unwrap())
        .unwrap();
    let recorded = seen.borrow();
    assert_eq!(recorded.len(), 1);
    let decoded: ToolHandleEvent = serde_json::from_value(recorded[0].clone()).unwrap();
    assert_eq!(decoded, event);
    assert!(session.shutdown().is_empty());
}
