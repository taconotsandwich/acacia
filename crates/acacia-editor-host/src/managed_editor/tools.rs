//! Calls into the C# editor tools of the running startup session: which one
//! is active, and its pointer, key and draw callbacks.

use std::path::PathBuf;

use acacia_editor_protocol::viewport::ToolPointerButton;

use super::bootstrap::BOOTSTRAP_TYPE;
use super::{ManagedEditorInvokeError, required_file_for_invoke, shared_managed_editor_host};
use crate::viewport_contract::{ToolShape, ToolView};

/// What a tool did with an event. A captured pointer goes to the tool alone
/// until it is released.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolResponse {
    Ignored,
    Handled,
    Captured,
}

/// The pointer phase of the button offered to the tool. `Drag` is a move while the tool has
/// the pointer captured.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolPointerPhase {
    Down,
    Move,
    Drag,
    Up,
}

/// The modifier keys held during a tool event.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ToolModifiers {
    pub shift: bool,
    pub control: bool,
    pub alt: bool,
    pub meta: bool,
}

impl ToolModifiers {
    fn bits(self) -> i32 {
        i32::from(self.shift)
            | i32::from(self.control) << 1
            | i32::from(self.alt) << 2
            | i32::from(self.meta) << 3
    }
}

/// A pointer event in the world viewport: the panel position and the world
/// ray under it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ToolPointer {
    pub phase: ToolPointerPhase,
    pub button: ToolPointerButton,
    pub modifiers: ToolModifiers,
    pub position: [f32; 2],
    pub ray_origin: [f32; 3],
    pub ray_direction: [f32; 3],
    pub view_projection: [f32; 16],
    pub view_size: [f32; 2],
}

/// Called with the view and no output to draw and return the drawing's
/// size, then with no view and a buffer to copy it.
type DrawStartupToolFn = unsafe extern "C" fn(*const u8, i32, *mut u8, i32) -> i32;

#[cfg(feature = "editor-package-acacia-terrain2d")]
mod terrain2d;
#[cfg(feature = "editor-package-acacia-terrain2d")]
pub(crate) use terrain2d::terrain_shape_tool;

#[cfg(feature = "editor-package-acacia-tilemap3d")]
pub(crate) fn tilemap_brush(
    request: &acacia_editor_protocol::EditorHostRequest,
) -> Result<acacia_editor_protocol::EditorHostValue, ManagedEditorInvokeError> {
    tool_query("InvokeTilemap3DBrush", request)
}

pub(super) fn tool_query(
    callback: &str,
    request: &acacia_editor_protocol::EditorHostRequest,
) -> Result<acacia_editor_protocol::EditorHostValue, ManagedEditorInvokeError> {
    let editor = Editor::bind()?;
    // SAFETY: every `callback` passed here is an `EditorPluginBootstrap` tool
    // query with the `DrawStartupToolFn` request/result signature.
    let invoke: DrawStartupToolFn = unsafe {
        editor
            .host
            .runtime()
            .get_function_pointer(&editor.assembly, BOOTSTRAP_TYPE, callback)
    }?;
    let request =
        serde_json::to_vec(request).map_err(|_| ManagedEditorInvokeError::InvalidInput)?;
    let length =
        i32::try_from(request.len()).map_err(|_| ManagedEditorInvokeError::InvalidInput)?;
    // SAFETY: `request` is live for `length` bytes, and a null result with no
    // capacity only asks for the result size.
    let size = unsafe { invoke(request.as_ptr(), length, std::ptr::null_mut(), 0) };
    if !(1..=MAX_DRAWING_BYTES).contains(&size) {
        return Err(editor.failed(size));
    }
    let mut bytes = vec![0; size as usize];
    // SAFETY: `bytes` holds `size` writable bytes, the capacity passed.
    let copied = unsafe { invoke(std::ptr::null(), 0, bytes.as_mut_ptr(), size) };
    if copied != size {
        return Err(editor.failed(copied));
    }
    serde_json::from_slice(&bytes).map_err(|error| ManagedEditorInvokeError::BootstrapFailed {
        code: -1,
        detail: format!("Invalid tool query response: {error}"),
    })
}

const MAX_DRAWING_BYTES: i32 = 16 * 1024 * 1024;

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
    let editor = Editor::bind()?;
    // SAFETY: every `method` passed here is an `EditorPluginBootstrap` tool
    // call that takes one UTF-8 id and returns `int`.
    let activate: unsafe extern "C" fn(*const u8, i32) -> i32 = unsafe {
        editor
            .host
            .runtime()
            .get_function_pointer(&editor.assembly, BOOTSTRAP_TYPE, method)
    }?;
    let bytes = id.as_bytes();
    let length = i32::try_from(bytes.len()).map_err(|_| ManagedEditorInvokeError::InvalidInput)?;
    // SAFETY: `bytes` is live for `length` bytes.
    match unsafe { activate(bytes.as_ptr(), length) } {
        1 => Ok(true),
        0 => Ok(false),
        code => Err(editor.failed(code)),
    }
}

pub fn tool_pointer(pointer: &ToolPointer) -> Result<ToolResponse, ManagedEditorInvokeError> {
    let editor = Editor::bind()?;
    // SAFETY: `EditorPluginBootstrap.PointerStartupTool` takes the phase,
    // button and modifiers and a pointer to 26 floats, and returns `int`.
    let send: unsafe extern "C" fn(i32, i32, i32, *const f32) -> i32 = unsafe {
        editor.host.runtime().get_function_pointer(
            &editor.assembly,
            BOOTSTRAP_TYPE,
            "PointerStartupTool",
        )
    }?;
    let phase = match pointer.phase {
        ToolPointerPhase::Down => 0,
        ToolPointerPhase::Move => 1,
        ToolPointerPhase::Drag => 2,
        ToolPointerPhase::Up => 3,
    };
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
            phase,
            pointer.button as i32,
            pointer.modifiers.bits(),
            values.as_ptr(),
        )
    };
    editor.response(code)
}

/// Offer a key to the active tool. `key` is the key's control name, such as
/// `"Escape"` or `"KeyW"`.
pub fn tool_key(
    key: &str,
    pressed: bool,
    modifiers: ToolModifiers,
) -> Result<ToolResponse, ManagedEditorInvokeError> {
    let editor = Editor::bind()?;
    // SAFETY: `EditorPluginBootstrap.KeyStartupTool` takes a UTF-8 key name,
    // the pressed flag and the modifiers, and returns `int`.
    let send: unsafe extern "C" fn(*const u8, i32, i32, i32) -> i32 = unsafe {
        editor.host.runtime().get_function_pointer(
            &editor.assembly,
            BOOTSTRAP_TYPE,
            "KeyStartupTool",
        )
    }?;
    let bytes = key.as_bytes();
    let length = i32::try_from(bytes.len()).map_err(|_| ManagedEditorInvokeError::InvalidInput)?;
    // SAFETY: `bytes` is live for `length` bytes.
    let code = unsafe { send(bytes.as_ptr(), length, i32::from(pressed), modifiers.bits()) };
    editor.response(code)
}

/// Run the active tool's draw callback for `view` and return the shapes it
/// drew.
pub fn draw_tool(view: &ToolView) -> Result<Vec<ToolShape>, ManagedEditorInvokeError> {
    let editor = Editor::bind()?;
    // SAFETY: `EditorPluginBootstrap.DrawStartupTool` has the
    // `DrawStartupToolFn` request/result signature.
    let draw: DrawStartupToolFn = unsafe {
        editor.host.runtime().get_function_pointer(
            &editor.assembly,
            BOOTSTRAP_TYPE,
            "DrawStartupTool",
        )
    }?;
    let request = serde_json::to_vec(view).map_err(|_| ManagedEditorInvokeError::InvalidInput)?;
    let length =
        i32::try_from(request.len()).map_err(|_| ManagedEditorInvokeError::InvalidInput)?;
    // SAFETY: `request` is live for `length` bytes, and a null result with no
    // capacity only asks for the result size.
    let size = unsafe { draw(request.as_ptr(), length, std::ptr::null_mut(), 0) };
    if !(1..=MAX_DRAWING_BYTES).contains(&size) {
        return Err(editor.failed(size));
    }
    let mut bytes = vec![0; size as usize];
    // SAFETY: `bytes` holds `size` writable bytes, the capacity passed.
    let copied = unsafe { draw(std::ptr::null(), 0, bytes.as_mut_ptr(), size) };
    if copied != size {
        return Err(editor.failed(copied));
    }
    serde_json::from_slice(&bytes).map_err(|error| ManagedEditorInvokeError::BootstrapFailed {
        code: -1,
        detail: format!("Invalid managed tool drawing: {error}"),
    })
}

struct Editor {
    host: &'static acacia_script_cs::hosting::bridge::CoreClrHost,
    assembly: PathBuf,
}

impl Editor {
    fn bind() -> Result<Self, ManagedEditorInvokeError> {
        let directory = super::paths::resolve_dotnet_dir()
            .ok_or(ManagedEditorInvokeError::DotnetDirNotFound)?;
        let config = required_file_for_invoke(directory.join("Acacia.Editor.runtimeconfig.json"))?;
        let assembly = required_file_for_invoke(directory.join("Acacia.Editor.dll"))?;
        let host = shared_managed_editor_host(&config)?;
        super::live_host::bind(host.runtime(), &assembly)?;
        Ok(Self { host, assembly })
    }

    fn response(&self, code: i32) -> Result<ToolResponse, ManagedEditorInvokeError> {
        match code {
            0 => Ok(ToolResponse::Ignored),
            1 => Ok(ToolResponse::Handled),
            2 => Ok(ToolResponse::Captured),
            code => Err(self.failed(code)),
        }
    }

    fn failed(&self, code: i32) -> ManagedEditorInvokeError {
        ManagedEditorInvokeError::BootstrapFailed {
            code,
            detail: super::bootstrap::read_error(self.host.runtime(), &self.assembly),
        }
    }
}
