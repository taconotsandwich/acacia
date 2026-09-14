use crate::viewport_contract::{GizmoTool, ViewportRenderer};
use acacia_editor::state::EditorTool;

pub fn active_tool_index(tool: &EditorTool) -> i32 {
    match tool {
        EditorTool::Select => 0,
        EditorTool::Move => 1,
        EditorTool::Rotate => 2,
        EditorTool::Scale => 3,
    }
}

pub fn apply_active_tool(renderer: &mut ViewportRenderer, tool: &EditorTool) -> i32 {
    match tool {
        EditorTool::Select => {
            renderer.set_gizmo_visible(false);
            0
        }
        EditorTool::Rotate => {
            renderer.set_gizmo_visible(true);
            renderer.set_gizmo_tool(GizmoTool::Rotate);
            2
        }
        EditorTool::Scale => {
            renderer.set_gizmo_visible(true);
            renderer.set_gizmo_tool(GizmoTool::Scale);
            3
        }
        EditorTool::Move => {
            renderer.set_gizmo_visible(true);
            renderer.set_gizmo_tool(GizmoTool::Move);
            1
        }
    }
}
