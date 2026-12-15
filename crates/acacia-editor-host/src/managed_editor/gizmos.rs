use acacia_editor_protocol::viewport::{GizmoBatch, GizmoBatchResult};

use super::{EditorBinding, ExtensionProvider, ManagedEditorInvokeError};
use crate::render_coordinator::gizmos::GizmoDrawing;

/// Called with a batch and no output to run it and return the result's size,
/// then with no batch and a buffer to copy the result.
type DrawStartupGizmosFn = unsafe extern "C" fn(*const u8, i32, *mut u8, i32) -> i32;

/// Runs gizmo batches in their owning editor session. The managed entry point
/// is resolved on the first batch and kept; each Rust provider owns its
/// callbacks.
#[derive(Default)]
pub struct EditorGizmoDrawing {
    entry: Option<(EditorBinding, DrawStartupGizmosFn)>,
    rust: Vec<super::RustEditor>,
}

impl EditorGizmoDrawing {
    pub fn new(rust: Vec<super::RustEditor>) -> Self {
        Self { rust, entry: None }
    }
    fn entry(&mut self) -> Result<&(EditorBinding, DrawStartupGizmosFn), ManagedEditorInvokeError> {
        if self.entry.is_none() {
            let binding = EditorBinding::bind()?;
            // SAFETY: `EditorPluginBootstrap.DrawStartupGizmos` takes a request and
            // a result buffer with their lengths and returns `int`.
            let draw: DrawStartupGizmosFn = unsafe { binding.fn_ptr("DrawStartupGizmos") }?;
            self.entry = Some((binding, draw));
        }
        Ok(self.entry.as_ref().expect("gizmo entry initialized above"))
    }

    fn run(&mut self, batch: &GizmoBatch) -> Result<GizmoBatchResult, ManagedEditorInvokeError> {
        let request = serde_json::to_vec(batch).map_err(|_| ManagedEditorInvokeError::InvalidInput)?;
        let (binding, draw) = self.entry()?;
        // The frame holds the session, so the drawers run without the host.
        let _detached = super::live_host::HostScope::detach();
        // SAFETY: `DrawStartupGizmos` implements the two-phase exchange protocol.
        let bytes =
            unsafe { acacia_editor_protocol::callback::exchange_bytes(&request, |r, l, o, c| draw(r, l, o, c)) }
                .map_err(|error| binding.map_exchange_error(error, "Managed gizmo result"))?;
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
    ) -> Result<GizmoBatchResult, crate::render_coordinator::gizmos::GizmoDrawError> {
        use crate::render_coordinator::gizmos::GizmoDrawError;
        match provider {
            ExtensionProvider::CoreClr => Ok(self.run(batch)?),
            provider => {
                let editor = self
                    .rust
                    .iter()
                    .find(|editor| editor.provider() == provider)
                    .ok_or(GizmoDrawError::NoRustProvider)?;
                let request = serde_json::to_value(batch)?;
                // Both providers draw from authored data while the frame owns
                // the session. Editor services cannot be reentered here.
                let _detached = super::live_host::HostScope::detach();
                Ok(serde_json::from_value(editor.call("gizmos", request)?)?)
            }
        }
    }
}
