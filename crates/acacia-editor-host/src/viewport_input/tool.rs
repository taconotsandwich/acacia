use crate::viewport_contract::{GizmoTool, ViewportRenderer};
use acacia_editor::state::{BuiltinTool, ToolId};

/// Show the transform gizmo the active tool drives. Select and declared
/// tools show none.
pub fn apply_active_tool(renderer: &mut ViewportRenderer, tool: &ToolId) {
    let gizmo = match tool.builtin() {
        Some(BuiltinTool::Move) => Some(GizmoTool::Move),
        Some(BuiltinTool::Rotate) => Some(GizmoTool::Rotate),
        Some(BuiltinTool::Scale) => Some(GizmoTool::Scale),
        Some(BuiltinTool::Select) | None => None,
    };
    renderer.set_gizmo_visible(gizmo.is_some());
    if let Some(gizmo) = gizmo {
        renderer.set_gizmo_tool(gizmo);
    }
}
