//! Script-owned runtime meshes: validated in-memory geometry stored in
//! [`RuntimeMeshRegistry`] without entering `AssetServer`, with RAII drop
//! cleanup and GPU upload keyed by `(handle, revision)`.

use acacia_core::engine::{MeshRefParts, glam_slice, mesh_ref_from_parts};
use std::sync::Arc;

use acacia_core::{Aabb3D, MeshRef, SlotTable, Vector2, Vector3, Vector4};
use acacia_ecs::Resource;
use acacia_gpu::{DroppedHandles, FinalizeOutcome, FinalizerRouter, RegisteredDroppedHandles};
use acacia_mesh::{Mesh, MeshVertexAttributes, bounds_from_positions, generate_normals, generate_tangents};
use acacia_rhi::Handle;
use glam::Vec3;

#[cfg(feature = "native-scripts")]
mod script_world;

/// Borrowed CPU vertex data passed when creating or updating a [`RuntimeMesh`].
///
/// `positions` and `indices` are required. `indices` is a counter-clockwise
/// triangle list. Each optional channel (`normals`, `uvs`, `colors`,
/// `tangents`) must be either empty or the same length as `positions`.
#[derive(Clone, Copy, Debug, Default)]
#[non_exhaustive]
pub struct MeshData<'a> {
    pub positions: &'a [Vector3],
    pub indices: &'a [u32],
    pub normals: &'a [Vector3],
    pub uvs: &'a [Vector2],
    /// Per-vertex linear color multipliers, not sRGB. A component may be
    /// above 1.
    pub colors: &'a [Vector4],
    pub tangents: &'a [Vector4],
}

impl<'a> MeshData<'a> {
    /// The triangles `indices` name between `positions`, with every optional
    /// channel empty.
    pub const fn new(positions: &'a [Vector3], indices: &'a [u32]) -> Self {
        Self {
            positions,
            indices,
            normals: &[],
            uvs: &[],
            colors: &[],
            tangents: &[],
        }
    }

    #[must_use]
    pub const fn with_normals(mut self, normals: &'a [Vector3]) -> Self {
        self.normals = normals;
        self
    }

    #[must_use]
    pub const fn with_uvs(mut self, uvs: &'a [Vector2]) -> Self {
        self.uvs = uvs;
        self
    }

    #[must_use]
    pub const fn with_colors(mut self, colors: &'a [Vector4]) -> Self {
        self.colors = colors;
        self
    }

    #[must_use]
    pub const fn with_tangents(mut self, tangents: &'a [Vector4]) -> Self {
        self.tangents = tangents;
        self
    }
}

impl MeshData<'_> {
    /// Compute area-weighted smooth vertex normals from triangle `positions`
    /// and counter-clockwise triangle-list `indices`.
    ///
    /// Uses the engine's canonical normal generator (`acacia_mesh::generate_normals`).
    /// Vertices with zero accumulated area fall back to `Vector3::UNIT_Y`.
    pub fn generate_normals(positions: &[Vector3], indices: &[u32]) -> Result<Vec<Vector3>, RuntimeMeshError> {
        validate_positions_and_indices(glam_slice(positions), indices)?;
        let raw_positions: Vec<[f32; 3]> = positions.iter().map(|p| p.to_array()).collect();
        let raw_normals = generate_normals(&raw_positions, indices);
        Ok(raw_normals.into_iter().map(Vector3::from_array).collect())
    }
}

/// Why creating, updating, or generating normals for a [`RuntimeMesh`] failed.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum RuntimeMeshError {
    #[error("mesh positions must be non-empty")]
    EmptyPositions,
    #[error("mesh indices must be non-empty")]
    EmptyIndices,
    #[error("mesh index count {count} must be a multiple of 3")]
    IndicesNotTriangular { count: usize },
    #[error("mesh index {index} is out of range for {vertex_count} vertices")]
    IndexOutOfRange { index: u32, vertex_count: usize },
    #[error("mesh {channel} length {found} must be 0 or match the vertex count {expected}")]
    ChannelLengthMismatch {
        channel: &'static str,
        expected: usize,
        found: usize,
    },
    #[error("mesh {channel} contains a NaN or infinite component")]
    NonFiniteVertexData { channel: &'static str },
    #[error("the world has no {0}, which runtime meshes need")]
    MissingResource(&'static str),
    #[error("the runtime mesh handle no longer names a live mesh")]
    InvalidHandle,
}

/// A live entry in [`RuntimeMeshRegistry`]: the validated CPU mesh and its
/// monotonic revision counter.
#[derive(Clone, Debug)]
pub struct RuntimeMeshEntry {
    mesh: Arc<Mesh>,
    revision: u64,
}

impl RuntimeMeshEntry {
    /// The validated CPU mesh geometry.
    pub fn mesh(&self) -> &Arc<Mesh> {
        &self.mesh
    }

    /// Monotonic revision incremented on every in-place update.
    pub const fn revision(&self) -> u64 {
        self.revision
    }

    /// Number of vertices in this mesh.
    pub fn vertex_count(&self) -> u32 {
        self.mesh.vertex_count() as u32
    }

    /// Number of indices in this mesh.
    pub fn index_count(&self) -> u32 {
        self.mesh.index_count() as u32
    }

    /// Local-space axis-aligned bounding box of this mesh.
    pub fn bounds(&self) -> Aabb3D {
        self.mesh.bounds()
    }
}

/// Generational handle to an entry in [`RuntimeMeshRegistry`].
pub type RuntimeMeshHandle = Handle<RuntimeMeshEntry>;

static FINALIZERS: FinalizerRouter<RuntimeMeshEntry> = FinalizerRouter::new();

/// ECS resource storing script-created runtime meshes in generational slots.
///
/// Runtime meshes never enter `AssetServer`, carry no `AssetId`, and are never
/// saved into node files.
pub struct RuntimeMeshRegistry {
    meshes: SlotTable<RuntimeMeshEntry>,
    dropped: RegisteredDroppedHandles<RuntimeMeshEntry>,
    change_revision: u64,
}

impl Resource for RuntimeMeshRegistry {}

impl Default for RuntimeMeshRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl RuntimeMeshRegistry {
    pub fn new() -> Self {
        let (dropped, first_gen, last_gen) = FINALIZERS.register();
        Self {
            meshes: SlotTable::with_generation_range(first_gen, last_gen),
            dropped,
            change_revision: 0,
        }
    }

    /// The queue a dropped [`RuntimeMesh`] pushes its handle onto; `RenderPlugin3D`
    /// drains it in `PostRender` and evicts the matching GPU buffers.
    pub fn dropped_handles(&self) -> DroppedHandles<RuntimeMeshEntry> {
        self.dropped.handles()
    }

    /// Queue `handle` for destruction on the registry that created it, safe to
    /// call from threads with no bound world (such as the CLR finalizer thread).
    pub fn queue_finalized(handle: RuntimeMeshHandle) -> FinalizeOutcome {
        FINALIZERS.queue_drop(handle)
    }

    /// Monotonic counter incremented whenever an existing runtime mesh is
    /// updated or destroyed, letting systems such as `InstanceTable` skip
    /// runtime-mesh scans on idle frames.
    pub const fn change_revision(&self) -> u64 {
        self.change_revision
    }

    /// Validate `data` and store a new runtime mesh, returning its handle.
    pub fn create(&mut self, data: &MeshData<'_>) -> Result<RuntimeMeshHandle, RuntimeMeshError> {
        let mesh = build_runtime_mesh(data)?;
        let (index, generation) = self
            .meshes
            .insert(RuntimeMeshEntry {
                mesh: Arc::new(mesh),
                revision: 1,
            })
            .expect("runtime mesh table capacity exceeds u32::MAX");
        Ok(Handle::from_parts(index, generation).expect("runtime mesh generation must be non-zero"))
    }

    /// Validate `data` and replace the geometry of `handle` in place.
    ///
    /// On error the existing entry is left untouched.
    pub fn update(&mut self, handle: RuntimeMeshHandle, data: &MeshData<'_>) -> Result<(), RuntimeMeshError> {
        let mesh = build_runtime_mesh(data)?;
        let entry = self
            .meshes
            .get_mut(handle.index(), handle.generation())
            .map_err(|_| RuntimeMeshError::InvalidHandle)?;
        entry.mesh = Arc::new(mesh);
        entry.revision = entry.revision.wrapping_add(1).max(1);
        self.change_revision = self.change_revision.wrapping_add(1);
        Ok(())
    }

    /// Remove `handle` from the registry, returning `true` if it was live.
    pub fn destroy(&mut self, handle: RuntimeMeshHandle) -> bool {
        if self.meshes.remove(handle.index(), handle.generation()).is_ok() {
            self.change_revision = self.change_revision.wrapping_add(1);
            true
        } else {
            false
        }
    }

    /// Look up a live runtime mesh entry by handle.
    pub fn get(&self, handle: RuntimeMeshHandle) -> Option<&RuntimeMeshEntry> {
        self.meshes.get(handle.index(), handle.generation()).ok()
    }

    /// Number of live runtime meshes currently stored.
    pub fn len(&self) -> usize {
        self.meshes.len()
    }

    /// Whether no live runtime meshes are stored.
    pub fn is_empty(&self) -> bool {
        self.meshes.is_empty()
    }
}

/// An owning handle to a script-created runtime mesh, the twin of C#
/// `RuntimeMesh`.
///
/// It lives in the world's `RuntimeMeshRegistry`, reached by name through
/// `ScriptCtx`, so it behaves identically from the host and from a Rust script
/// plugin. Dropping it queues its handle on the registry's dropped list, and
/// `RenderPlugin3D` destroys the entry and its GPU buffers in `PostRender`.
pub struct RuntimeMesh {
    handle: RuntimeMeshHandle,
    vertex_count: u32,
    index_count: u32,
    bounds: Aabb3D,
    dropped: DroppedHandles<RuntimeMeshEntry>,
}

impl RuntimeMesh {
    /// Number of vertices in this mesh.
    pub const fn vertex_count(&self) -> u32 {
        self.vertex_count
    }

    /// Number of indices in this mesh.
    pub const fn index_count(&self) -> u32 {
        self.index_count
    }

    /// Local-space axis-aligned bounding box of this mesh.
    pub const fn bounds(&self) -> Aabb3D {
        self.bounds
    }

    pub(crate) const fn handle(&self) -> RuntimeMeshHandle {
        self.handle
    }
}

impl From<&RuntimeMesh> for MeshRef {
    fn from(mesh: &RuntimeMesh) -> Self {
        mesh_ref_from_parts(MeshRefParts::Runtime(mesh.handle().value()))
    }
}

impl Drop for RuntimeMesh {
    fn drop(&mut self) {
        self.dropped.push(self.handle);
    }
}

fn validate_positions_and_indices(positions: &[Vec3], indices: &[u32]) -> Result<(), RuntimeMeshError> {
    let vertex_count = positions.len();
    if vertex_count == 0 {
        return Err(RuntimeMeshError::EmptyPositions);
    }
    if positions.iter().any(|p| !p.is_finite()) {
        return Err(RuntimeMeshError::NonFiniteVertexData { channel: "positions" });
    }
    if indices.is_empty() {
        return Err(RuntimeMeshError::EmptyIndices);
    }
    if !indices.len().is_multiple_of(3) {
        return Err(RuntimeMeshError::IndicesNotTriangular { count: indices.len() });
    }
    if let Some(&index) = indices.iter().find(|&&index| index as usize >= vertex_count) {
        return Err(RuntimeMeshError::IndexOutOfRange { index, vertex_count });
    }
    Ok(())
}

fn check_optional_len(channel: &'static str, expected: usize, found: usize) -> Result<(), RuntimeMeshError> {
    if found != 0 && found != expected {
        return Err(RuntimeMeshError::ChannelLengthMismatch {
            channel,
            expected,
            found,
        });
    }
    Ok(())
}

/// Validate `data` and build an in-memory [`Mesh`] without binary encoding.
fn build_runtime_mesh(data: &MeshData<'_>) -> Result<Mesh, RuntimeMeshError> {
    validate_positions_and_indices(glam_slice(data.positions), data.indices)?;
    let vertex_count = data.positions.len();

    check_optional_len("normals", vertex_count, data.normals.len())?;
    check_optional_len("uvs", vertex_count, data.uvs.len())?;
    check_optional_len("colors", vertex_count, data.colors.len())?;
    check_optional_len("tangents", vertex_count, data.tangents.len())?;

    if data.normals.iter().any(|n| !n.is_finite()) {
        return Err(RuntimeMeshError::NonFiniteVertexData { channel: "normals" });
    }
    if data.uvs.iter().any(|uv| !uv.is_finite()) {
        return Err(RuntimeMeshError::NonFiniteVertexData { channel: "uvs" });
    }
    if data.colors.iter().any(|c| !c.is_finite()) {
        return Err(RuntimeMeshError::NonFiniteVertexData { channel: "colors" });
    }
    if data.tangents.iter().any(|t| !t.is_finite()) {
        return Err(RuntimeMeshError::NonFiniteVertexData { channel: "tangents" });
    }

    let positions: Vec<[f32; 3]> = data.positions.iter().map(|p| p.to_array()).collect();
    let normals: Vec<[f32; 3]> = data.normals.iter().map(|n| n.to_array()).collect();
    let uvs: Vec<[f32; 2]> = data.uvs.iter().map(|uv| uv.to_array()).collect();
    let colors: Vec<[f32; 4]> = data.colors.iter().map(|c| c.to_array()).collect();
    let indices: Vec<u32> = data.indices.to_vec();

    let has_normals = !normals.is_empty();
    let has_uvs = !uvs.is_empty();
    let vertex_format = match (has_normals, has_uvs) {
        (true, true) => MeshVertexAttributes::PositionNormalUV,
        (true, false) => MeshVertexAttributes::PositionNormal,
        (false, _) => MeshVertexAttributes::Position,
    };

    let tangents = if !data.tangents.is_empty() {
        data.tangents.iter().map(|t| t.to_array()).collect()
    } else if has_normals && has_uvs {
        generate_tangents(&positions, &normals, &uvs, &indices)
    } else {
        Vec::new()
    };
    let uv_sets = if has_uvs { vec![uvs.clone()] } else { Vec::new() };
    let bounds = bounds_from_positions(&positions);

    Ok(acacia_mesh::engine::mesh_from_data(acacia_mesh::engine::MeshData {
        positions,
        normals,
        uvs,
        uv_sets,
        colors,
        tangents,
        indices,
        bounds,
        vertex_format,
        lods: Vec::new(),
    }))
}

#[cfg(test)]
#[path = "tests/runtime_mesh/mod.rs"]
mod tests;
