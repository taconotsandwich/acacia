use acacia_editor_protocol::viewport::{ToolModifiers, ToolPointerEvent, ToolResponse, ToolShape, ToolView};
use serde_json::{Value, json};

use super::{EditorServices, ExtensionProvider, managed_editor};

fn response(value: Value) -> Result<ToolResponse, String> {
    serde_json::from_value(value).map_err(|_| "The Rust editor tool returned an invalid response".into())
}

fn invoke_tool_pointer(
    services: &EditorServices,
    id: &str,
    pointer: &ToolPointerEvent,
) -> Result<ToolResponse, String> {
    let provider = services.extension_invocations.borrow().tool(id)?;
    match provider {
        ExtensionProvider::CoreClr => managed_editor::tool_pointer(pointer).map_err(|error| error.to_string()),
        provider => {
            let payload = serde_json::to_value(pointer).map_err(|error| error.to_string())?;
            response(services.call_rust_editor(provider, "toolPointer", payload)?)
        }
    }
}

impl EditorServices {
    pub(super) fn invoke_tool_available(&self, provider: ExtensionProvider, id: &str) -> Result<bool, String> {
        match provider {
            ExtensionProvider::CoreClr => managed_editor::tool_available(id).map_err(|error| error.to_string()),
            provider => self
                .call_rust_editor(provider, "toolAvailable", id.into())?
                .as_bool()
                .ok_or_else(|| "The Rust editor tool returned an invalid availability".into()),
        }
    }

    pub(super) fn invoke_tool_activation(&self, id: &str, active: bool) -> Result<bool, String> {
        let provider = self.extension_invocations.borrow().tool(id)?;
        let id = if active { id } else { "" };
        match provider {
            ExtensionProvider::CoreClr => managed_editor::activate_tool(id).map_err(|error| error.to_string()),
            provider => self
                .call_rust_editor(provider, "activateTool", id.into())?
                .as_bool()
                .ok_or_else(|| "The Rust editor tool returned an invalid activation result".into()),
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn invoke_tool_pointer(&self, id: &str, pointer: &ToolPointerEvent) -> Result<ToolResponse, String> {
        invoke_tool_pointer(self, id, pointer)
    }

    #[cfg(not(any(test, feature = "test-support")))]
    pub(crate) fn invoke_tool_pointer(&self, id: &str, pointer: &ToolPointerEvent) -> Result<ToolResponse, String> {
        invoke_tool_pointer(self, id, pointer)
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
            provider => {
                let modifiers = serde_json::to_value(keys).map_err(|error| error.to_string())?;
                response(services_call_key(self, provider, key, pressed, modifiers)?)
            }
        }
    }

    pub(super) fn invoke_tool_draw(&self, id: &str, view: &ToolView) -> Result<Vec<ToolShape>, String> {
        let provider = self.extension_invocations.borrow().tool(id)?;
        match provider {
            ExtensionProvider::CoreClr => managed_editor::draw_tool(view).map_err(|error| error.to_string()),
            provider => {
                let view = serde_json::to_value(view).map_err(|error| error.to_string())?;
                serde_json::from_value(self.call_rust_editor(provider, "drawTool", view)?)
                    .map_err(|error| format!("The Rust editor tool drew invalid shapes: {error}"))
            }
        }
    }
}

fn services_call_key(
    services: &EditorServices,
    provider: ExtensionProvider,
    key: &str,
    pressed: bool,
    modifiers: Value,
) -> Result<Value, String> {
    services.call_rust_editor(
        provider,
        "toolKey",
        json!({"key": key, "pressed": pressed, "modifiers": modifiers}),
    )
}
