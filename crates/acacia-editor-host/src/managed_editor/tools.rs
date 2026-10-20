//! Calls into the C# editor tools of the running startup session: which one
//! is active, and its pointer, key and draw callbacks.

use std::path::PathBuf;

use super::{required_file_for_invoke, shared_managed_editor_host, ManagedEditorInvokeError};
use crate::viewport_contract::GizmoLine;

/// What a tool did with an event. A captured pointer goes to the tool alone
/// until it is released.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolResponse {
    Ignored,
    Handled,
    Captured,
}

/// The primary button's pointer phase. `Drag` is a move while the tool has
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
    pub modifiers: ToolModifiers,
    pub position: [f32; 2],
    pub ray_origin: [f32; 3],
    pub ray_direction: [f32; 3],
}

/// Floats per drawn line: from, to, then the colour's four channels.
const LINE_FLOATS: usize = 10;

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
    let activate = editor.callback::<unsafe extern "C" fn(*const u8, i32) -> i32>(method)?;
    let bytes = id.as_bytes();
    let length = i32::try_from(bytes.len()).map_err(|_| ManagedEditorInvokeError::InvalidInput)?;
    match unsafe { activate(bytes.as_ptr(), length) } {
        1 => Ok(true),
        0 => Ok(false),
        code => Err(editor.failed(code)),
    }
}

pub fn tool_pointer(pointer: &ToolPointer) -> Result<ToolResponse, ManagedEditorInvokeError> {
    let editor = Editor::bind()?;
    let send = editor
        .callback::<unsafe extern "C" fn(i32, i32, *const f32) -> i32>("PointerStartupTool")?;
    let phase = match pointer.phase {
        ToolPointerPhase::Down => 0,
        ToolPointerPhase::Move => 1,
        ToolPointerPhase::Drag => 2,
        ToolPointerPhase::Up => 3,
    };
    let [x, y] = pointer.position;
    let [ox, oy, oz] = pointer.ray_origin;
    let [dx, dy, dz] = pointer.ray_direction;
    let values = [x, y, ox, oy, oz, dx, dy, dz];
    let code = unsafe { send(phase, pointer.modifiers.bits(), values.as_ptr()) };
    editor.response(code)
}

/// Offer a key to the active tool. `key` is the key's control name, such as
/// `"Escape"` or `"W"`.
pub fn tool_key(
    key: &str,
    pressed: bool,
    modifiers: ToolModifiers,
) -> Result<ToolResponse, ManagedEditorInvokeError> {
    let editor = Editor::bind()?;
    let send = editor
        .callback::<unsafe extern "C" fn(*const u8, i32, i32, i32) -> i32>("KeyStartupTool")?;
    let bytes = key.as_bytes();
    let length = i32::try_from(bytes.len()).map_err(|_| ManagedEditorInvokeError::InvalidInput)?;
    let code = unsafe { send(bytes.as_ptr(), length, i32::from(pressed), modifiers.bits()) };
    editor.response(code)
}

/// Run the active tool's draw callback and return the lines it drew.
pub fn draw_tool() -> Result<Vec<GizmoLine>, ManagedEditorInvokeError> {
    let editor = Editor::bind()?;
    let draw = editor.callback::<unsafe extern "C" fn(*mut f32, i32) -> i32>("DrawStartupTool")?;
    let count = unsafe { draw(std::ptr::null_mut(), 0) };
    if !(0..=16 * 1024 * 1024).contains(&count) || !(count as usize).is_multiple_of(LINE_FLOATS) {
        return Err(editor.failed(count));
    }
    if count == 0 {
        return Ok(Vec::new());
    }
    let mut values = vec![0.0f32; count as usize];
    let copied = unsafe { draw(values.as_mut_ptr(), count) };
    if copied != count {
        return Err(editor.failed(copied));
    }
    let (lines, _) = values.as_chunks::<LINE_FLOATS>();
    Ok(lines
        .iter()
        .map(|&[fx, fy, fz, tx, ty, tz, r, g, b, a]| GizmoLine {
            from: [fx, fy, fz],
            to: [tx, ty, tz],
            rgba: [r, g, b, a].map(|channel| (channel.clamp(0.0, 1.0) * 255.0).round() as u8),
        })
        .collect())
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

    fn callback<T>(&self, method: &str) -> Result<T, ManagedEditorInvokeError> {
        Ok(super::bootstrap::resolve_callback::<T>(
            self.host.runtime(),
            &self.assembly,
            method,
        )?)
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
