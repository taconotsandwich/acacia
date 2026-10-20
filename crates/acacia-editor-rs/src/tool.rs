use serde::{Deserialize, Serialize};

mod key;
pub use key::Key;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ToolResponse {
    #[default]
    Ignored,
    Handled,
    Captured,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ToolPointerPhase {
    Down,
    Move,
    Drag,
    Up,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ToolModifiers {
    pub shift: bool,
    pub control: bool,
    pub alt: bool,
    pub meta: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolPointerEvent {
    pub phase: ToolPointerPhase,
    pub modifiers: ToolModifiers,
    pub position: [f32; 2],
    pub ray_origin: [f32; 3],
    pub ray_direction: [f32; 3],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ToolKeyEvent {
    pub key: Key,
    pub pressed: bool,
    pub modifiers: ToolModifiers,
}

pub struct ToolDrawContext {
    lines: Vec<serde_json::Value>,
}

impl ToolDrawContext {
    #[cfg(feature = "plugin")]
    pub(crate) fn new() -> Self {
        Self { lines: Vec::new() }
    }

    pub fn line(&mut self, from: [f32; 3], to: [f32; 3], color: [f32; 4]) -> Result<(), String> {
        if from
            .iter()
            .chain(&to)
            .chain(&color)
            .any(|value| !value.is_finite())
        {
            return Err("Tool drawing coordinates and colors must be finite".into());
        }
        self.lines
            .push(serde_json::json!({"from": from, "to": to, "color": color}));
        Ok(())
    }

    #[cfg(feature = "plugin")]
    pub(crate) fn finish(self) -> serde_json::Value {
        self.lines.into()
    }
}

pub trait EditorTool {
    fn is_available(&self) -> Result<bool, String> {
        Ok(true)
    }
    fn on_enable(&mut self) -> Result<(), String> {
        Ok(())
    }
    fn on_activated(&mut self) -> Result<(), String> {
        Ok(())
    }
    fn on_pointer(&mut self, _event: &ToolPointerEvent) -> Result<ToolResponse, String> {
        Ok(ToolResponse::Ignored)
    }
    fn on_key(&mut self, _event: &ToolKeyEvent) -> Result<ToolResponse, String> {
        Ok(ToolResponse::Ignored)
    }
    fn on_draw(&mut self, _draw: &mut ToolDrawContext) -> Result<(), String> {
        Ok(())
    }
    fn on_will_be_deactivated(&mut self) -> Result<(), String> {
        Ok(())
    }
    fn on_disable(&mut self) -> Result<(), String> {
        Ok(())
    }
}

#[cfg(feature = "plugin")]
pub trait DeclaredEditorTool: EditorTool {
    const ID: &'static str;
}

#[cfg(feature = "plugin")]
pub struct EditorTools;

#[cfg(feature = "plugin")]
impl EditorTools {
    pub fn set_active(tool: &str) -> Result<(), String> {
        crate::EditorContext::current()?
            .invoke(
                "Acacia.Editor.Authoring.EditorTools.SetActive",
                serde_json::json!({"tool": tool}),
            )
            .map(|_| ())
    }

    pub fn set_active_type<T: DeclaredEditorTool>() -> Result<(), String> {
        Self::set_active(T::ID)
    }

    pub fn get_registered_tools() -> Result<Vec<acacia_script_rs::editor::EditorTool>, String> {
        crate::EditorContext::current()?.check_active()?;
        let mut tools: Vec<_> = acacia_script_rs::editor::EDITOR_DECLARATIONS
            .iter()
            .filter_map(|entry| match entry.kind {
                acacia_script_rs::editor::EditorDeclarationKind::Tool(tool) => Some(tool),
                _ => None,
            })
            .collect();
        tools.sort_by_key(|tool| (tool.order, tool.display_name, tool.id));
        Ok(tools)
    }
}

#[cfg(feature = "plugin")]
#[doc(hidden)]
pub struct ToolFactory {
    pub id: &'static str,
    pub plugin: &'static str,
    pub type_name: &'static str,
    pub create: fn() -> Box<dyn EditorTool>,
}

#[cfg(feature = "plugin")]
#[acacia_script_rs::editor::linkme::distributed_slice]
#[linkme(crate = acacia_script_rs::editor::linkme)]
#[doc(hidden)]
pub static EDITOR_TOOL_FACTORIES: [ToolFactory] = [..];
