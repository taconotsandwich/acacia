use std::path::PathBuf;
use std::rc::Rc;

use acacia_script_cs::hosting::bridge::CoreClrHost;

use super::ExtensionProvider;
use super::{ManagedEditorInvokeError, required_file_for_invoke, shared_managed_editor_host};
use crate::render_coordinator::gizmos::{GizmoBatch, GizmoBatchResult, GizmoDrawing};

/// Called with a batch and no output to run it and return the result's size,
/// then with no batch and a buffer to copy the result.
type DrawStartupGizmosFn = unsafe extern "C" fn(*const u8, i32, *mut u8, i32) -> i32;

const MAX_RESULT_BYTES: i32 = 16 * 1024 * 1024;

/// Runs gizmo batches in their owning editor session. The managed entry point
/// is resolved on the first batch and kept; each Rust provider owns its
/// callbacks.
#[derive(Default)]
pub struct EditorGizmoDrawing {
    entry: Option<(&'static CoreClrHost, PathBuf, DrawStartupGizmosFn)>,
    rust: Vec<super::RustEditor>,
}

impl EditorGizmoDrawing {
    pub fn new(rust: Vec<super::RustEditor>) -> Self {
        Self { rust, entry: None }
    }
    fn entry(
        &mut self,
    ) -> Result<(&'static CoreClrHost, PathBuf, DrawStartupGizmosFn), ManagedEditorInvokeError>
    {
        if let Some((host, assembly, draw)) = &self.entry {
            return Ok((host, assembly.clone(), *draw));
        }
        let directory = super::paths::resolve_dotnet_dir()
            .ok_or(ManagedEditorInvokeError::DotnetDirNotFound)?;
        let config = required_file_for_invoke(directory.join("Acacia.Editor.runtimeconfig.json"))?;
        let assembly = required_file_for_invoke(directory.join("Acacia.Editor.dll"))?;
        let host = shared_managed_editor_host(&config)?;
        super::live_host::bind(host.runtime(), &assembly)?;
        // SAFETY: `EditorPluginBootstrap.DrawStartupGizmos` takes a request and
        // a result buffer with their lengths and returns `int`.
        let draw: DrawStartupGizmosFn = unsafe {
            host.runtime().get_function_pointer(
                &assembly,
                super::bootstrap::BOOTSTRAP_TYPE,
                "DrawStartupGizmos",
            )
        }?;
        self.entry = Some((host, assembly.clone(), draw));
        Ok((host, assembly, draw))
    }

    fn run(&mut self, batch: &GizmoBatch) -> Result<GizmoBatchResult, ManagedEditorInvokeError> {
        let request =
            serde_json::to_vec(batch).map_err(|_| ManagedEditorInvokeError::InvalidInput)?;
        let length =
            i32::try_from(request.len()).map_err(|_| ManagedEditorInvokeError::InvalidInput)?;
        let (host, assembly, draw) = self.entry()?;
        // The frame holds the session, so the drawers run without the host.
        let _detached = super::live_host::HostScope::detach();
        // SAFETY: `request` is live for `length` bytes, and a null result with
        // no capacity only asks for the result size.
        let size = unsafe { draw(request.as_ptr(), length, std::ptr::null_mut(), 0) };
        if !(1..=MAX_RESULT_BYTES).contains(&size) {
            return Err(ManagedEditorInvokeError::BootstrapFailed {
                code: size,
                detail: super::bootstrap::read_error(host.runtime(), &assembly),
            });
        }
        let mut bytes = vec![0; size as usize];
        // SAFETY: `bytes` holds `size` writable bytes, the capacity passed.
        if unsafe { draw(std::ptr::null(), 0, bytes.as_mut_ptr(), size) } != size {
            return Err(ManagedEditorInvokeError::BootstrapFailed {
                code: -1,
                detail: "Managed gizmo result changed during transfer".into(),
            });
        }
        serde_json::from_slice(&bytes).map_err(|error| ManagedEditorInvokeError::BootstrapFailed {
            code: -1,
            detail: format!("Invalid managed gizmo result: {error}"),
        })
    }
}

impl GizmoDrawing for EditorGizmoDrawing {
    fn draw(
        &mut self,
        provider: ExtensionProvider,
        batch: &GizmoBatch,
    ) -> Result<GizmoBatchResult, String> {
        match provider {
            ExtensionProvider::CoreClr => self.run(batch).map_err(|error| error.to_string()),
            provider => {
                let editor = self
                    .rust
                    .iter()
                    .find(|editor| editor.provider() == provider)
                    .ok_or("No executable Rust editor code draws these gizmos")?;
                let request = serde_json::to_value(batch).map_err(|error| error.to_string())?;
                // Both providers draw from authored data while the frame owns
                // the session. Editor services cannot be reentered here.
                let _detached = super::live_host::HostScope::detach();
                serde_json::from_value(editor.call("gizmos", request)?)
                    .map_err(|error| error.to_string())
            }
        }
    }
}
