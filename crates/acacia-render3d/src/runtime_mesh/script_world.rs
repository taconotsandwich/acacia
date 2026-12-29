//! The `RuntimeMesh` calls of a Rust script, reaching [`RuntimeMeshRegistry`]
//! through [`ScriptCtx`] so they work identically from the host and from a
//! Rust plugin dylib.

use acacia_script_host::access::{CallAccess, layout_claim};
use acacia_script_host::ctx::ScriptCtx;
use acacia_script_host::registry::records::{CLAIM_AXIS_RESOURCE_READ, CLAIM_AXIS_RESOURCE_WRITE, LayoutClaim};

use super::{MeshData, RuntimeMesh, RuntimeMeshError, RuntimeMeshRegistry};

impl CallAccess for RuntimeMesh {
    const READ: &'static [LayoutClaim] = &[layout_claim::<RuntimeMeshRegistry>(
        "RuntimeMeshRegistry",
        CLAIM_AXIS_RESOURCE_READ,
    )];
    const WRITE: &'static [LayoutClaim] = &[layout_claim::<RuntimeMeshRegistry>(
        "RuntimeMeshRegistry",
        CLAIM_AXIS_RESOURCE_WRITE,
    )];
}

impl RuntimeMesh {
    /// Create a runtime mesh from validated `data`.
    pub fn new(ctx: &mut ScriptCtx<'_>, data: &MeshData<'_>) -> Result<Self, RuntimeMeshError> {
        let mut registry = ctx
            .resource_mut::<RuntimeMeshRegistry>()
            .ok_or(RuntimeMeshError::MissingResource("RuntimeMeshRegistry"))?;
        let handle = registry.create(data)?;
        let entry = registry.get(handle).expect("fresh runtime mesh handle must exist");
        Ok(Self {
            handle,
            vertex_count: entry.vertex_count(),
            index_count: entry.index_count(),
            bounds: entry.bounds(),
            dropped: registry.dropped_handles(),
        })
    }

    /// Replace this runtime mesh's geometry in place from validated `data`.
    ///
    /// On error the previous geometry and cached metadata are left unchanged.
    pub fn update(&mut self, ctx: &mut ScriptCtx<'_>, data: &MeshData<'_>) -> Result<(), RuntimeMeshError> {
        let mut registry = ctx
            .resource_mut::<RuntimeMeshRegistry>()
            .ok_or(RuntimeMeshError::MissingResource("RuntimeMeshRegistry"))?;
        registry.update(self.handle, data)?;
        let entry = registry
            .get(self.handle)
            .expect("updated runtime mesh handle must exist");
        self.vertex_count = entry.vertex_count();
        self.index_count = entry.index_count();
        self.bounds = entry.bounds();
        Ok(())
    }
}
