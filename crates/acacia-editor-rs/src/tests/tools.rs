use crate::{EditorPluginSession, json};

#[test]
fn inactive_tools_ignore_input_and_draw_nothing() {
    let session = EditorPluginSession::new(|_, _| panic!("An inactive tool called the host"));
    assert_eq!(
        session
            .call(
                "toolPointer",
                &json!({
                    "phase": "down", "button": "primary", "position": [2.0, 3.0],
                    "rayOrigin": [0.0, 0.0, 1.0], "rayDirection": [0.0, 0.0, -1.0],
                    "viewProjection": glam::Mat4::IDENTITY.to_cols_array(), "viewSize": [256.0, 256.0],
                    "modifiers": {}
                })
            )
            .unwrap(),
        "ignored"
    );
    assert_eq!(
        session
            .call("toolKey", &json!({"key": "KeyP", "pressed": true, "modifiers": {}}))
            .unwrap(),
        "ignored"
    );
    assert_eq!(
        session.call("drawTool", &json!(null)).unwrap(),
        json!({"shapes": [], "handles": []})
    );
}

use crate::{
    EditorContext, EditorTool, EditorTools, GizmoDepthMode, ToolDrawContext, ToolKeyEvent, ToolPointerEvent,
    ToolResponse, editor_tool,
};
use acacia_input_core::Key;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

#[derive(Default)]
struct Paint {
    strokes: u32,
}

fn note(name: &str) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    EditorContext::current()?.invoke("fixture.tool", json!({"name": name}))?;
    Ok(())
}

#[editor_tool("fixture.paint", name = "Paint", icon = "assets/icons/paint.png", order = 4)]
impl EditorTool for Paint {
    fn is_available(&self) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
        Ok(EditorContext::current()?
            .invoke("fixture.available", json!(null))?
            .as_bool()
            .unwrap())
    }
    fn on_enable(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        assert!(
            EditorTools::get_registered_tools()?
                .iter()
                .any(|tool| tool.id == "fixture.paint")
        );
        note("enable")
    }
    fn on_activated(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        note("activate")
    }
    fn on_pointer(
        &mut self,
        event: &ToolPointerEvent,
    ) -> Result<ToolResponse, Box<dyn std::error::Error + Send + Sync>> {
        assert!(event.modifiers.control);
        assert_eq!(event.position, [2.0, 3.0]);
        assert_eq!(event.ray_direction, [0.0, 0.0, -1.0]);
        self.strokes += 1;
        note("pointer")?;
        Ok(ToolResponse::Captured)
    }
    fn on_key(&mut self, event: &ToolKeyEvent) -> Result<ToolResponse, Box<dyn std::error::Error + Send + Sync>> {
        assert_eq!(event.key, Key::KeyP);
        assert!(event.pressed);
        note("key")?;
        Ok(ToolResponse::Handled)
    }
    fn on_draw(&mut self, draw: &mut ToolDrawContext) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        note("draw")?;
        assert_eq!(draw.pixels_to_world([0.0, 0.0, 0.0])?, 0.5);
        draw.line(
            [self.strokes as f32, 0.0, 0.0],
            [2.0, 3.0, 4.0],
            [0.25, 0.5, 1.0, 1.0],
            GizmoDepthMode::Overlay,
        )?;
        Ok(())
    }
    fn on_will_be_deactivated(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        note("deactivate")
    }
    fn on_disable(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        note("disable")
    }
}

#[crate::shortcut("fixture.activate.paint", "Ctrl+Alt+P")]
fn activate_paint() {
    EditorTools::set_active_type::<Paint>().unwrap();
}

#[test]
fn tool_instances_run_lifecycle_pointer_key_draw_and_availability() {
    let calls = Rc::new(RefCell::new(Vec::new()));
    let heard = Rc::clone(&calls);
    let available = Rc::new(Cell::new(true));
    let read = Rc::clone(&available);
    let session = EditorPluginSession::new(move |route, arguments| match route {
        "fixture.tool" => {
            heard.borrow_mut().push(arguments["name"].as_str().unwrap().to_owned());
            Ok(json!(null))
        }
        "fixture.available" => Ok(json!(read.get())),
        "Acacia.Editor.Window.Tools.SetActive" => {
            assert_eq!(arguments["tool"], "fixture.paint");
            heard.borrow_mut().push("setActive".into());
            Ok(json!(null))
        }
        _ => panic!("Unexpected route {route}"),
    });
    assert!(EditorTools::get_registered_tools().is_err());
    assert!(session.enable_tools().is_empty());
    assert!(session.enable_tools().is_empty());
    assert_eq!(session.call("hasTool", &json!("fixture.paint")).unwrap(), true);
    assert_eq!(session.call("toolAvailable", &json!("fixture.paint")).unwrap(), true);
    session.call("command", &json!("fixture.activate.paint")).unwrap();
    assert_eq!(session.call("activateTool", &json!("fixture.paint")).unwrap(), true);
    assert_eq!(
        session
            .call(
                "toolPointer",
                &json!({
                    "phase": "down", "button": "primary", "position": [2.0, 3.0], "rayOrigin": [0.0, 0.0, 1.0],
                    "rayDirection": [0.0, 0.0, -1.0], "modifiers": {"control": true},
                    "viewProjection": glam::Mat4::IDENTITY.to_cols_array(), "viewSize": [256.0, 256.0]
                })
            )
            .unwrap(),
        "captured"
    );
    assert_eq!(
        session
            .call("toolKey", &json!({"key": "KeyP", "pressed": true, "modifiers": {}}))
            .unwrap(),
        "handled"
    );
    assert_eq!(
        session
            .call(
                "toolKey",
                &json!({"key": "UnknownKey", "pressed": true, "modifiers": {}})
            )
            .unwrap(),
        "ignored"
    );
    assert!(matches!(
        session.call("drawTool", &json!(null)),
        Err(crate::EditorSessionError::DecodeArguments(_))
    ));
    assert_eq!(
        session.call("drawTool", &view()).unwrap(),
        json!({
            "shapes": [{
                "kind": "line", "from": [1.0, 0.0, 0.0], "to": [2.0, 3.0, 4.0],
                "color": [0.25, 0.5, 1.0, 1.0], "depthMode": "overlay"
            }],
            "handles": []
        })
    );
    available.set(false);
    assert_eq!(session.call("toolAvailable", &json!("fixture.paint")).unwrap(), false);
    assert_eq!(session.call("activateTool", &json!("fixture.paint")).unwrap(), false);
    assert_eq!(
        session.call("drawTool", &json!(null)).unwrap(),
        json!({"shapes": [], "handles": []})
    );
    assert!(session.shutdown().is_empty());
    assert!(session.shutdown().is_empty());
    assert_eq!(
        *calls.borrow(),
        [
            "enable",
            "setActive",
            "activate",
            "pointer",
            "key",
            "draw",
            "deactivate",
            "disable"
        ]
    );
    assert!(session.call("activateTool", &json!("fixture.paint")).is_err());
}

#[test]
fn a_tool_that_fails_enable_has_no_executable_instance() {
    let session = EditorPluginSession::new(|route, arguments| {
        assert_eq!(route, "fixture.tool");
        assert_eq!(arguments["name"], "enable");
        Err("enable refused".into())
    });
    let failures = session.enable_tools();
    assert_eq!(failures.len(), 1);
    assert!(failures[0].contains("enable refused"));
    assert_eq!(session.call("hasTool", &json!("fixture.paint")).unwrap(), false);
    assert!(matches!(
        session.call("activateTool", &json!("fixture.paint")),
        Err(crate::EditorSessionError::ToolNotEnabled { id }) if id == "fixture.paint"
    ));
    assert!(session.shutdown().is_empty());
}

/// A view of the world square -1..1 on 4 logical pixels, so a pixel covers
/// half a world unit.
fn view() -> crate::Value {
    json!({"viewProjection": glam::Mat4::IDENTITY.to_cols_array(), "size": [4.0, 4.0]})
}

#[test]
fn tool_drawing_writes_each_shape_and_measures_pixels() {
    let mut draw = ToolDrawContext::new(&view()).unwrap();
    let red = [1.0, 0.0, 0.0, 1.0];
    let mesh: crate::AssetId = "00000000-0000-0000-0000-000000000007".parse().unwrap();
    draw.triangle(
        [0.0; 3],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        red,
        GizmoDepthMode::DepthTested,
    )
    .unwrap();
    draw.wire_box([0.0; 3], [2.0; 3], red, GizmoDepthMode::Overlay).unwrap();
    assert!(
        draw.line([0.0; 3], [1.0; 3], red, GizmoDepthMode::Occluded(1.5))
            .is_err()
    );
    draw.mesh(mesh, glam::Mat4::from_translation(glam::Vec3::X), red)
        .unwrap();
    draw.screen_square([0.0; 3], 8.0, red).unwrap();
    draw.screen_disc([0.0; 3], 6.0, red).unwrap();
    assert!(draw.screen_square([0.0; 3], -1.0, red).is_err());
    assert!(
        draw.line([f32::NAN; 3], [0.0; 3], red, GizmoDepthMode::Overlay)
            .is_err()
    );
    assert!(draw.mesh(crate::AssetId::NIL, glam::Mat4::IDENTITY, red).is_err());
    assert_eq!(draw.pixels_to_world([0.25, 0.0, 0.5]).unwrap(), 0.5);

    let mut world = glam::Mat4::IDENTITY.to_cols_array();
    world[12] = 1.0;
    assert_eq!(
        draw.finish(),
        json!({
            "shapes": [
                {"kind": "triangle", "a": [0.0, 0.0, 0.0], "b": [1.0, 0.0, 0.0], "c": [0.0, 1.0, 0.0], "color": red, "depthMode": "depthTested"},
                {
                    "kind": "wireBox", "center": [0.0, 0.0, 0.0], "size": [2.0, 2.0, 2.0],
                    "color": red, "depthMode": "overlay"
                },
                {"kind": "mesh", "mesh": "00000000-0000-0000-0000-000000000007", "world": world, "tint": red},
                {"kind": "screenSquare", "at": [0.0, 0.0, 0.0], "pixels": 8.0, "color": red},
                {"kind": "screenDisc", "at": [0.0, 0.0, 0.0], "pixels": 6.0, "color": red},
            ],
            "handles": []
        })
    );
}

#[test]
fn a_tool_icon_in_neither_the_project_nor_a_package_is_a_compile_error() {
    trybuild::TestCases::new().compile_fail("tests/fixtures/tool_bad_icon.rs");
}
