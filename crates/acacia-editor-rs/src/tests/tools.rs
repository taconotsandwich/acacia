use crate::{json, EditorPluginSession};

#[test]
fn inactive_tools_ignore_input_and_draw_nothing() {
    let session = EditorPluginSession::new(|_, _| panic!("An inactive tool called the host"));
    assert_eq!(
        session
            .call(
                "toolPointer",
                &json!({
                    "phase": "down", "position": [2.0, 3.0],
                    "rayOrigin": [0.0, 0.0, 1.0], "rayDirection": [0.0, 0.0, -1.0],
                    "modifiers": {}
                })
            )
            .unwrap(),
        "ignored"
    );
    assert_eq!(
        session
            .call(
                "toolKey",
                &json!({"key": "P", "pressed": true, "modifiers": {}})
            )
            .unwrap(),
        "ignored"
    );
    assert_eq!(session.call("drawTool", &json!(null)).unwrap(), json!([]));
}

use crate::{
    editor_tool, EditorContext, EditorTool, EditorTools, Key, ToolDrawContext, ToolKeyEvent,
    ToolPointerEvent, ToolResponse,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

#[derive(Default)]
struct Paint {
    strokes: u32,
}

fn note(name: &str) -> Result<(), String> {
    EditorContext::current()?
        .invoke("fixture.tool", json!({"name": name}))
        .map(|_| ())
}

#[editor_tool(
    "fixture.paint",
    name = "Paint",
    icon = "assets/icons/paint.png",
    order = 4
)]
impl EditorTool for Paint {
    fn is_available(&self) -> Result<bool, String> {
        Ok(EditorContext::current()?
            .invoke("fixture.available", json!(null))?
            .as_bool()
            .unwrap())
    }
    fn on_enable(&mut self) -> Result<(), String> {
        assert!(EditorTools::get_registered_tools()?
            .iter()
            .any(|tool| tool.id == "fixture.paint"));
        note("enable")
    }
    fn on_activated(&mut self) -> Result<(), String> {
        note("activate")
    }
    fn on_pointer(&mut self, event: &ToolPointerEvent) -> Result<ToolResponse, String> {
        assert!(event.modifiers.control);
        assert_eq!(event.position, [2.0, 3.0]);
        assert_eq!(event.ray_direction, [0.0, 0.0, -1.0]);
        self.strokes += 1;
        note("pointer")?;
        Ok(ToolResponse::Captured)
    }
    fn on_key(&mut self, event: &ToolKeyEvent) -> Result<ToolResponse, String> {
        assert_eq!(event.key, Key::P);
        assert!(event.pressed);
        note("key")?;
        Ok(ToolResponse::Handled)
    }
    fn on_draw(&mut self, draw: &mut ToolDrawContext) -> Result<(), String> {
        note("draw")?;
        draw.line(
            [self.strokes as f32, 0.0, 0.0],
            [2.0, 3.0, 4.0],
            [0.25, 0.5, 1.0, 1.0],
        )
    }
    fn on_will_be_deactivated(&mut self) -> Result<(), String> {
        note("deactivate")
    }
    fn on_disable(&mut self) -> Result<(), String> {
        note("disable")
    }
}

#[acacia_script_rs::editor::shortcut("fixture.activate.paint", "Ctrl+Alt+P")]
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
            heard
                .borrow_mut()
                .push(arguments["name"].as_str().unwrap().to_owned());
            Ok(json!(null))
        }
        "fixture.available" => Ok(json!(read.get())),
        "Acacia.Editor.Authoring.EditorTools.SetActive" => {
            assert_eq!(arguments["tool"], "fixture.paint");
            heard.borrow_mut().push("setActive".into());
            Ok(json!(null))
        }
        _ => panic!("Unexpected route {route}"),
    });
    assert!(EditorTools::get_registered_tools().is_err());
    assert!(session.enable_tools().is_empty());
    assert!(session.enable_tools().is_empty());
    assert_eq!(
        session.call("hasTool", &json!("fixture.paint")).unwrap(),
        true
    );
    assert_eq!(
        session
            .call("toolAvailable", &json!("fixture.paint"))
            .unwrap(),
        true
    );
    session
        .call("command", &json!("fixture.activate.paint"))
        .unwrap();
    assert_eq!(
        session
            .call("activateTool", &json!("fixture.paint"))
            .unwrap(),
        true
    );
    assert_eq!(
        session
            .call(
                "toolPointer",
                &json!({
                    "phase": "down", "position": [2.0, 3.0], "rayOrigin": [0.0, 0.0, 1.0],
                    "rayDirection": [0.0, 0.0, -1.0], "modifiers": {"control": true}
                })
            )
            .unwrap(),
        "captured"
    );
    assert_eq!(
        session
            .call(
                "toolKey",
                &json!({"key": "P", "pressed": true, "modifiers": {}})
            )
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
    assert_eq!(
        session.call("drawTool", &json!(null)).unwrap(),
        json!([
            {"from": [1.0, 0.0, 0.0], "to": [2.0, 3.0, 4.0], "color": [0.25, 0.5, 1.0, 1.0]}
        ])
    );
    available.set(false);
    assert_eq!(
        session
            .call("toolAvailable", &json!("fixture.paint"))
            .unwrap(),
        false
    );
    assert_eq!(
        session
            .call("activateTool", &json!("fixture.paint"))
            .unwrap(),
        false
    );
    assert_eq!(session.call("drawTool", &json!(null)).unwrap(), json!([]));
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
    assert!(session
        .call("activateTool", &json!("fixture.paint"))
        .is_err());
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
    assert_eq!(
        session.call("hasTool", &json!("fixture.paint")).unwrap(),
        false
    );
    assert!(session
        .call("activateTool", &json!("fixture.paint"))
        .unwrap_err()
        .contains("not enabled"));
    assert!(session.shutdown().is_empty());
}
