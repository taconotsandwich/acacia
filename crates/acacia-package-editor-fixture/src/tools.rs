//! The viewport tools of the host's tool test. Their calls log to
//! `calls.txt` while the `tools` part is on.

use acacia_editor_rs::{
    EditorContext, EditorTool, EditorTools, GizmoDepthMode, Key, ToolDrawContext, ToolKeyEvent, ToolPointerEvent,
    ToolPointerPhase, ToolResponse, editor_tool, json, menu_item,
};

use crate::record::{part, record};

fn note(name: &str) {
    if part("tools") {
        record(name);
    }
}

#[derive(Default)]
struct RustPaint {
    strokes: u32,
}

#[editor_tool("fixture.paint", name = "Rust Paint", icon = "assets/icons/paint.png")]
impl EditorTool for RustPaint {
    fn on_enable(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        assert!(
            EditorTools::get_registered_tools()?
                .iter()
                .any(|tool| tool.id == "fixture.paint")
        );
        note("tool:enabled");
        Ok(())
    }

    fn on_activated(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        note("tool:activated");
        Ok(())
    }

    fn on_pointer(
        &mut self,
        event: &ToolPointerEvent,
    ) -> Result<ToolResponse, Box<dyn std::error::Error + Send + Sync>> {
        match event.phase {
            ToolPointerPhase::Down => {
                note("tool:down");
                self.strokes += 1;
                EditorContext::current()?.invoke(
                    "Acacia.Editor.Session.WorldNodes.CreateNode",
                    json!({"options": {"name": "Rust tool node", "dimension": "general"}}),
                )?;
                Ok(ToolResponse::Captured)
            }
            ToolPointerPhase::Drag => {
                note("tool:drag");
                Ok(ToolResponse::Handled)
            }
            ToolPointerPhase::Up => {
                note("tool:up");
                Ok(ToolResponse::Handled)
            }
            ToolPointerPhase::Move => Ok(ToolResponse::Ignored),
        }
    }

    fn on_key(&mut self, event: &ToolKeyEvent) -> Result<ToolResponse, Box<dyn std::error::Error + Send + Sync>> {
        if event.key == Key::KeyP {
            note("tool:key");
            return Ok(ToolResponse::Handled);
        }
        if event.key == Key::KeyX {
            return Err("Rust tool key failure".into());
        }
        Ok(ToolResponse::Ignored)
    }

    fn on_draw(&mut self, draw: &mut ToolDrawContext) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        note("tool:draw");
        draw.line(
            [self.strokes as f32, 0.0, 0.0],
            [2.0, 3.0, 4.0],
            [0.25, 0.5, 1.0, 1.0],
            GizmoDepthMode::Overlay,
        )?;
        Ok(())
    }

    fn on_will_be_deactivated(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        note("tool:deactivated");
        Ok(())
    }

    fn on_disable(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        note("tool:disabled");
        Ok(())
    }
}

#[derive(Default)]
struct Unavailable;

#[editor_tool("fixture.unavailable", icon = "assets/icons/unavailable.png")]
impl EditorTool for Unavailable {
    fn is_available(&self) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
        Ok(false)
    }
}

#[derive(Default)]
struct CameraTool;

#[editor_tool(
    "fixture.camera",
    icon = "assets/icons/camera.png",
    component_target = "acacia.render3d.Camera3D",
    dimensions = ["3d"]
)]
impl EditorTool for CameraTool {
    fn on_activated(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        note("camera:activated");
        Ok(())
    }

    fn on_will_be_deactivated(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        note("camera:deactivated");
        Ok(())
    }
}

#[menu_item("Fixture/Activate Paint")]
fn activate_paint() {
    EditorTools::set_active_type::<RustPaint>().unwrap();
}
