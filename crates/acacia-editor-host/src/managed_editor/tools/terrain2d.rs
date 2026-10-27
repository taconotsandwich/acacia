use super::ManagedEditorInvokeError;
use acacia_editor_protocol::{EditorHostRequest, EditorHostValue};

pub(crate) fn terrain_shape_tool(
    request: &EditorHostRequest,
) -> Result<EditorHostValue, ManagedEditorInvokeError> {
    super::tool_query("InvokeTerrain2DShapeTool", request)
}
