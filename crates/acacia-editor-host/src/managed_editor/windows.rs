use std::collections::BTreeSet;

use super::{required_file_for_invoke, shared_managed_editor_host, ManagedEditorInvokeError};

pub fn open_windows() -> Result<BTreeSet<String>, ManagedEditorInvokeError> {
    let directory =
        super::paths::resolve_dotnet_dir().ok_or(ManagedEditorInvokeError::DotnetDirNotFound)?;
    let config = required_file_for_invoke(directory.join("Acacia.Editor.runtimeconfig.json"))?;
    let assembly = required_file_for_invoke(directory.join("Acacia.Editor.dll"))?;
    let host = shared_managed_editor_host(&config)?;
    super::live_host::bind(host.runtime(), &assembly)?;
    let read = super::bootstrap::resolve_callback::<unsafe extern "C" fn(*mut u8, i32) -> i32>(
        host.runtime(),
        &assembly,
        "ReadStartupWindows",
    )?;
    let size = unsafe { read(std::ptr::null_mut(), 0) };
    if !(1..=16 * 1024 * 1024).contains(&size) {
        return Err(ManagedEditorInvokeError::BootstrapFailed {
            code: size,
            detail: super::bootstrap::read_error(host.runtime(), &assembly),
        });
    }
    let mut bytes = vec![0; size as usize];
    if unsafe { read(bytes.as_mut_ptr(), size) } != size {
        return Err(ManagedEditorInvokeError::BootstrapFailed {
            code: -1,
            detail: "Managed window snapshot changed during transfer".into(),
        });
    }
    serde_json::from_slice(&bytes).map_err(|error| ManagedEditorInvokeError::BootstrapFailed {
        code: -1,
        detail: format!("Invalid managed window snapshot: {error}"),
    })
}
