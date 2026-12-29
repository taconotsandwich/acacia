//! Calls into the C# editor tools of the running startup session: which one
//! is active, and its pointer, key and draw callbacks.

use acacia_editor_protocol::viewport::{
    ToolDrawOutput, ToolHandleEvent, ToolModifiers, ToolPointerEvent, ToolResponse, ToolView,
};

use super::{EditorBinding, ManagedEditorInvokeError};

pub(crate) fn tool_query(
    callback: &str,
    request: &acacia_editor_protocol::EditorHostRequest,
) -> Result<acacia_editor_protocol::EditorHostValue, ManagedEditorInvokeError> {
    EditorBinding::bind()?.exchange_json(callback, "tool query response", request)
}

/// Make the tool `id` the active C# tool, or no tool for an empty id. The
/// tool that was active is told it will be deactivated first. `Ok(false)`
/// means the tool said it is not available, and none is active.
pub fn activate_tool(id: &str) -> Result<bool, ManagedEditorInvokeError> {
    tool_bool("ActivateStartupTool", id)
}

pub fn tool_available(id: &str) -> Result<bool, ManagedEditorInvokeError> {
    tool_bool("IsStartupToolAvailable", id)
}

fn tool_bool(method: &str, id: &str) -> Result<bool, ManagedEditorInvokeError> {
    let editor = EditorBinding::bind()?;
    // SAFETY: every `method` passed here is an `EditorPluginBootstrap` tool
    // call that takes one UTF-8 id and returns `int`.
    let activate: unsafe extern "C" fn(*const u8, i32) -> i32 = unsafe { editor.fn_ptr(method) }?;
    let bytes = id.as_bytes();
    let length = i32::try_from(bytes.len()).map_err(|_| ManagedEditorInvokeError::InvalidInput)?;
    // SAFETY: `bytes` is live for `length` bytes.
    match unsafe { activate(bytes.as_ptr(), length) } {
        1 => Ok(true),
        0 => Ok(false),
        code => Err(editor.failed(code)),
    }
}

pub fn tool_pointer(pointer: &ToolPointerEvent) -> Result<ToolResponse, ManagedEditorInvokeError> {
    let editor = EditorBinding::bind()?;
    // SAFETY: `EditorPluginBootstrap.PointerStartupTool` takes the phase,
    // button and modifiers and a pointer to 26 floats, and returns `int`.
    let send: unsafe extern "C" fn(i32, i32, i32, *const f32) -> i32 = unsafe { editor.fn_ptr("PointerStartupTool") }?;
    let [x, y] = pointer.position;
    let [ox, oy, oz] = pointer.ray_origin;
    let [dx, dy, dz] = pointer.ray_direction;
    let mut values = [0.0; 26];
    values[..8].copy_from_slice(&[x, y, ox, oy, oz, dx, dy, dz]);
    values[8..24].copy_from_slice(&pointer.view_projection);
    values[24..].copy_from_slice(&pointer.view_size);
    // SAFETY: `values` holds the 26 floats the tool reads.
    let code = unsafe {
        send(
            pointer.phase as i32,
            pointer.button as i32,
            pointer.modifiers.bits(),
            values.as_ptr(),
        )
    };
    ToolResponse::from_code(code).ok_or_else(|| editor.failed(code))
}

/// Offer a key to the active tool. `key` is the key's control name, such as
/// `"Escape"` or `"KeyW"`.
pub fn tool_key(key: &str, pressed: bool, modifiers: ToolModifiers) -> Result<ToolResponse, ManagedEditorInvokeError> {
    let editor = EditorBinding::bind()?;
    // SAFETY: `EditorPluginBootstrap.KeyStartupTool` takes a UTF-8 key name,
    // the pressed flag and the modifiers, and returns `int`.
    let send: unsafe extern "C" fn(*const u8, i32, i32, i32) -> i32 = unsafe { editor.fn_ptr("KeyStartupTool") }?;
    let bytes = key.as_bytes();
    let length = i32::try_from(bytes.len()).map_err(|_| ManagedEditorInvokeError::InvalidInput)?;
    // SAFETY: `bytes` is live for `length` bytes.
    let code = unsafe { send(bytes.as_ptr(), length, i32::from(pressed), modifiers.bits()) };
    ToolResponse::from_code(code).ok_or_else(|| editor.failed(code))
}

/// Deliver a declarative handle event to the active tool.
pub fn tool_handle(event: &ToolHandleEvent) -> Result<(), ManagedEditorInvokeError> {
    let editor = EditorBinding::bind()?;
    let bytes = serde_json::to_vec(event).map_err(|_| ManagedEditorInvokeError::InvalidInput)?;
    let length = i32::try_from(bytes.len()).map_err(|_| ManagedEditorInvokeError::InvalidInput)?;
    // SAFETY: `EditorPluginBootstrap.HandleStartupTool` takes a UTF-8 JSON buffer
    // of length `length` and returns 0 on success or a negative error code.
    let send: unsafe extern "C" fn(*const u8, i32) -> i32 = unsafe { editor.fn_ptr("HandleStartupTool") }?;
    // SAFETY: `bytes` is live for `length` bytes.
    match unsafe { send(bytes.as_ptr(), length) } {
        0 => Ok(()),
        code => Err(editor.failed(code)),
    }
}

/// Run the active tool's draw callback for `view` and return the shapes and
/// declarative handles it emitted.
pub fn draw_tool(view: &ToolView) -> Result<ToolDrawOutput, ManagedEditorInvokeError> {
    EditorBinding::bind()?.exchange_json("DrawStartupTool", "managed tool drawing", view)
}
