use serde::Deserialize;
use serde_json::{json, Value};

use super::{managed_editor, EditorServices, ExtensionProvider};
use crate::{
    managed_editor::{ToolModifiers, ToolPointer, ToolPointerPhase, ToolResponse},
    viewport_contract::GizmoLine,
};

fn modifiers(value: ToolModifiers) -> Value {
    json!({"shift": value.shift, "control": value.control, "alt": value.alt, "meta": value.meta})
}

fn response(value: Value) -> Result<ToolResponse, String> {
    match value.as_str() {
        Some("ignored") => Ok(ToolResponse::Ignored),
        Some("handled") => Ok(ToolResponse::Handled),
        Some("captured") => Ok(ToolResponse::Captured),
        _ => Err("The Rust editor tool returned an invalid response".into()),
    }
}

impl EditorServices {
    pub(super) fn invoke_tool_available(
        &self,
        provider: ExtensionProvider,
        id: &str,
    ) -> Result<bool, String> {
        match provider {
            ExtensionProvider::CoreClr => {
                managed_editor::tool_available(id).map_err(|error| error.to_string())
            }
            ExtensionProvider::Rust => self
                .call_rust_editor("toolAvailable", id.into())?
                .as_bool()
                .ok_or_else(|| "The Rust editor tool returned an invalid availability".into()),
        }
    }

    pub(super) fn invoke_tool_activation(&self, id: &str, active: bool) -> Result<bool, String> {
        let provider = self.extension_invocations.borrow().tool(id)?;
        let id = if active { id } else { "" };
        match provider {
            ExtensionProvider::CoreClr => {
                managed_editor::activate_tool(id).map_err(|error| error.to_string())
            }
            ExtensionProvider::Rust => self
                .call_rust_editor("activateTool", id.into())?
                .as_bool()
                .ok_or_else(|| "The Rust editor tool returned an invalid activation result".into()),
        }
    }

    pub(crate) fn invoke_tool_pointer(
        &self,
        id: &str,
        pointer: &ToolPointer,
    ) -> Result<ToolResponse, String> {
        let provider = self.extension_invocations.borrow().tool(id)?;
        match provider {
            ExtensionProvider::CoreClr => managed_editor::tool_pointer(pointer).map_err(|error| error.to_string()),
            ExtensionProvider::Rust => response(self.call_rust_editor("toolPointer", json!({
                "phase": match pointer.phase { ToolPointerPhase::Down => "down", ToolPointerPhase::Move => "move", ToolPointerPhase::Drag => "drag", ToolPointerPhase::Up => "up" },
                "position": pointer.position, "rayOrigin": pointer.ray_origin, "rayDirection": pointer.ray_direction,
                "modifiers": modifiers(pointer.modifiers),
            }))?),
        }
    }

    pub(crate) fn invoke_tool_key(
        &self,
        id: &str,
        key: &str,
        pressed: bool,
        keys: ToolModifiers,
    ) -> Result<ToolResponse, String> {
        let provider = self.extension_invocations.borrow().tool(id)?;
        match provider {
            ExtensionProvider::CoreClr => {
                managed_editor::tool_key(key, pressed, keys).map_err(|error| error.to_string())
            }
            ExtensionProvider::Rust => response(self.call_rust_editor(
                "toolKey",
                json!({"key": key, "pressed": pressed, "modifiers": modifiers(keys)}),
            )?),
        }
    }

    pub(super) fn invoke_tool_draw(&self, id: &str) -> Result<Vec<GizmoLine>, String> {
        let provider = self.extension_invocations.borrow().tool(id)?;
        match provider {
            ExtensionProvider::CoreClr => {
                managed_editor::draw_tool().map_err(|error| error.to_string())
            }
            ExtensionProvider::Rust => {
                #[derive(Deserialize)]
                struct Line {
                    from: [f32; 3],
                    to: [f32; 3],
                    color: [f32; 4],
                }
                let lines: Vec<Line> =
                    serde_json::from_value(self.call_rust_editor("drawTool", Value::Null)?)
                        .map_err(|error| error.to_string())?;
                Ok(lines
                    .into_iter()
                    .map(|line| GizmoLine {
                        from: line.from,
                        to: line.to,
                        rgba: line
                            .color
                            .map(|channel| (channel.clamp(0.0, 1.0) * 255.0).round() as u8),
                    })
                    .collect())
            }
        }
    }
}
