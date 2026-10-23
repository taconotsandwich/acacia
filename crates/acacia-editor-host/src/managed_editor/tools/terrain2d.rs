use acacia_editor_protocol::{EditorHostRequest, EditorHostValue};

use super::{DrawStartupToolFn, Editor, ManagedEditorInvokeError, MAX_DRAWING_BYTES};

pub(crate) fn terrain_shape_tool(
    request: &EditorHostRequest,
) -> Result<EditorHostValue, ManagedEditorInvokeError> {
    let editor = Editor::bind()?;
    let invoke = editor.callback::<DrawStartupToolFn>("InvokeTerrain2DShapeTool")?;
    let request =
        serde_json::to_vec(request).map_err(|_| ManagedEditorInvokeError::InvalidInput)?;
    let length =
        i32::try_from(request.len()).map_err(|_| ManagedEditorInvokeError::InvalidInput)?;
    let size = unsafe { invoke(request.as_ptr(), length, std::ptr::null_mut(), 0) };
    if !(1..=MAX_DRAWING_BYTES).contains(&size) {
        return Err(editor.failed(size));
    }
    let mut bytes = vec![0; size as usize];
    let copied = unsafe { invoke(std::ptr::null(), 0, bytes.as_mut_ptr(), size) };
    if copied != size {
        return Err(editor.failed(copied));
    }
    serde_json::from_slice(&bytes).map_err(|error| ManagedEditorInvokeError::BootstrapFailed {
        code: -1,
        detail: format!("Invalid terrain tool response: {error}"),
    })
}
