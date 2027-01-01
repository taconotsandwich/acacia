use std::sync::Arc;

use acacia_core::{Asset, AssetId, AssetRef, Resource, ShadowCastingMode, Vector2};
use acacia_ecs::{Component, ComponentClone};
use acacia_gpu::{BufferStore, GpuDevice};
use acacia_loader::Handle;
use acacia_mesh::{Mesh, MeshVertexAttributes, SurfaceVertex};
use acacia_node::DescriptorField;
use acacia_rhi::BufferUsages;

use crate::GlobalIllumination;
use crate::gpu_mesh::GpuMesh;
use crate::mesh_ref::{MeshRef, MeshRefParts};
use crate::runtime_mesh::{RuntimeMeshHandle, RuntimeMeshRegistry};

/// The asset type of a 3D material a renderer draws with, whatever its
/// shading model: `AssetRef<Material>` names a lit, PBR, stylized, unlit or
/// project shader material. It has no values; the renderer reads the material
/// that the reference names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Material {}

impl Resource for Material {}

impl Asset for Material {
    const TYPE_NAME: &'static str = "Material";
}

/// Identifies a material in the renderer's stores. Wraps `AssetId` (UUID v4) for stable serialization.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct MaterialId(pub AssetId);

impl From<AssetRef<Material>> for MaterialId {
    fn from(material: AssetRef<Material>) -> Self {
        Self(material.id())
    }
}

impl From<MaterialId> for AssetRef<Material> {
    fn from(material: MaterialId) -> Self {
        Self::new(material.0)
    }
}

/// A material reference is an asset reference on the wire and in the schema; the
/// newtype only distinguishes it in Rust.
impl DescriptorField for MaterialId {
    fn descriptor_field_type() -> acacia_api_desc::FieldType {
        AssetId::descriptor_field_type()
    }

    fn descriptor_default() -> Self {
        MaterialId(AssetId::descriptor_default())
    }

    fn encode_field(&self) -> acacia_binary::Value {
        self.0.encode_field()
    }

    fn decode_field(
        component: &str,
        field: &str,
        value: &acacia_binary::Value,
    ) -> Result<Self, acacia_node::NodeError> {
        AssetId::decode_field(component, field, value).map(MaterialId)
    }
}

/// References a mesh asset or [`crate::RuntimeMesh`] for rendering.
#[derive(Debug, Clone, acacia_node::NodeComponent)]
#[node_component(
    key = "acacia.render3d.MeshFilter",
    icon = acacia_node::EditorIcons::CUBE,
    category = Rendering,
    dimension = Requires3D
)]
pub struct MeshFilter {
    #[node_component(rename = "Mesh")]
    pub(crate) mesh: Handle<Mesh>,
    /// Script-assigned runtime mesh handle, never authored or serialized.
    #[node_component(skip)]
    pub(crate) runtime_mesh: Option<RuntimeMeshHandle>,
    /// Coarser alternatives to `mesh`, ordered highest to lowest detail, one
    /// per entry of the mesh asset's LOD table: LOD level `L + 1` draws
    /// `lod_meshes[L]`, and level 0 draws `mesh`. If empty, only `mesh` is
    /// used (no LOD switching). The LOD bridge fills this from the mesh
    /// asset, so it is derived state and never authored.
    #[node_component(skip)]
    pub(crate) lod_meshes: Vec<Handle<Mesh>>,
}

impl Default for MeshFilter {
    fn default() -> Self {
        Self {
            mesh: Handle::new(AssetId::NIL),
            runtime_mesh: None,
            lod_meshes: Vec::new(),
        }
    }
}

impl Component for MeshFilter {
    const CLONE: ComponentClone<Self> = ComponentClone::copy();

    fn name() -> &'static str {
        "MeshFilter"
    }
}

impl MeshFilter {
    /// The mesh reference this filter currently points to.
    pub fn mesh(&self) -> MeshRef {
        if let Some(handle) = self.runtime_mesh {
            return MeshRef::from_parts(MeshRefParts::Runtime(handle.value()));
        }
        let id = self.mesh.id();
        if id == AssetId::NIL {
            MeshRef::nil()
        } else {
            MeshRef::from_parts(MeshRefParts::Asset(id))
        }
    }

    /// Point this filter at an imported mesh asset, a [`crate::RuntimeMesh`],
    /// or [`MeshRef::nil()`].
    pub fn set_mesh(&mut self, mesh: MeshRef) {
        match mesh.parts() {
            MeshRefParts::Nil => {
                self.mesh = Handle::new(AssetId::NIL);
                self.runtime_mesh = None;
                self.lod_meshes.clear();
            }
            MeshRefParts::Asset(id) => {
                if self.runtime_mesh.is_some() || self.mesh.id() != id {
                    self.mesh = Handle::new(id);
                    self.runtime_mesh = None;
                    self.lod_meshes.clear();
                }
            }
            MeshRefParts::Runtime(bits) => {
                self.mesh = Handle::new(AssetId::NIL);
                self.runtime_mesh = RuntimeMeshHandle::from_bits(bits);
                self.lod_meshes.clear();
            }
        }
    }

    /// Builder setting [`Self::mesh`].
    #[must_use]
    pub fn with_mesh(mut self, mesh: MeshRef) -> Self {
        self.set_mesh(mesh);
        self
    }

    pub(crate) fn from_asset_handle(mesh: Handle<Mesh>) -> Self {
        Self {
            mesh,
            runtime_mesh: None,
            lod_meshes: Vec::new(),
        }
    }

    pub(crate) fn set_asset_handle(&mut self, mesh: Handle<Mesh>) {
        self.mesh = mesh;
        self.runtime_mesh = None;
    }

    /// Resolve the asset mesh handle for a selected LOD `level`.
    ///
    /// Level 0 is the primary `mesh` and level `L` is `lod_meshes[L - 1]`,
    /// matching the range `lod_select_system` produces
    /// (`0..=lod_meshes.len()`). Falls back to the primary `mesh` when `level`
    /// is out of range, so the common (no-LOD) case keeps drawing `mesh`.
    pub(crate) fn lod_mesh_handle(&self, level: u8) -> &Handle<Mesh> {
        usize::from(level)
            .checked_sub(1)
            .and_then(|index| self.lod_meshes.get(index))
            .unwrap_or(&self.mesh)
    }

    /// Resolve the primary CPU mesh, reading `runtime_meshes` when a runtime
    /// handle is set or the asset handle otherwise.
    pub(crate) fn resolve_mesh(&self, runtime_meshes: Option<&RuntimeMeshRegistry>) -> Option<Arc<Mesh>> {
        if let Some(handle) = self.runtime_mesh {
            return runtime_meshes
                .and_then(|registry| registry.get(handle))
                .map(|entry| Arc::clone(entry.mesh()));
        }
        self.mesh.get()
    }
}

/// Controls how an entity's mesh is rendered.
#[derive(Debug, Clone, acacia_node::NodeComponent, Component)]
#[node_component(
    key = "acacia.render3d.MeshRenderer",
    icon = acacia_node::EditorIcons::CUBE,
    category = Rendering,
    dimension = Requires3D
)]
#[component(enableable)]
pub struct MeshRenderer {
    #[node_component(rename = "Material")]
    pub(crate) material: MaterialId,
    #[node_component(rename = "SortLayer")]
    pub(crate) sort_layer: acacia_app::SortLayer,
    #[node_component(rename = "SortOrder")]
    pub(crate) sort_order: acacia_app::SortOrder,
    #[node_component(rename = "ShadowCastingMode")]
    pub(crate) shadow_casting_mode: ShadowCastingMode,
    #[node_component(rename = "ReceiveShadows", default = true)]
    pub(crate) receive_shadows: bool,
    #[node_component(rename = "GlobalIllumination")]
    pub(crate) global_illumination: GlobalIllumination,
    #[node_component(rename = "LightmapScale", default = 1.0)]
    pub(crate) lightmap_scale: f32,
}

impl Default for MeshRenderer {
    fn default() -> Self {
        Self {
            material: MaterialId(AssetId::new()),
            sort_layer: acacia_app::SortLayer::new(0),
            sort_order: acacia_app::SortOrder::new(0),
            shadow_casting_mode: ShadowCastingMode::On,
            receive_shadows: true,
            global_illumination: GlobalIllumination::ProbeVolumes,
            lightmap_scale: 1.0,
        }
    }
}

impl MeshRenderer {
    pub fn material(&self) -> AssetRef<Material> {
        self.material.into()
    }

    pub fn set_material(&mut self, material: AssetRef<Material>) {
        self.material = material.into();
    }

    #[must_use]
    pub fn with_material(mut self, material: AssetRef<Material>) -> Self {
        self.material = material.into();
        self
    }

    pub const fn sort_layer(&self) -> acacia_app::SortLayer {
        self.sort_layer
    }

    pub fn set_sort_layer(&mut self, sort_layer: acacia_app::SortLayer) {
        self.sort_layer = sort_layer;
    }

    #[must_use]
    pub const fn with_sort_layer(mut self, sort_layer: acacia_app::SortLayer) -> Self {
        self.sort_layer = sort_layer;
        self
    }

    pub const fn sort_order(&self) -> acacia_app::SortOrder {
        self.sort_order
    }

    pub fn set_sort_order(&mut self, sort_order: acacia_app::SortOrder) {
        self.sort_order = sort_order;
    }

    #[must_use]
    pub const fn with_sort_order(mut self, sort_order: acacia_app::SortOrder) -> Self {
        self.sort_order = sort_order;
        self
    }

    /// How this renderer participates in shadow-map and scene passes.
    pub const fn shadow_casting_mode(&self) -> ShadowCastingMode {
        self.shadow_casting_mode
    }

    /// Set how this renderer participates in shadow-map and scene passes.
    pub fn set_shadow_casting_mode(&mut self, shadow_casting_mode: ShadowCastingMode) {
        self.shadow_casting_mode = shadow_casting_mode;
    }

    /// Builder setting [`Self::shadow_casting_mode`].
    #[must_use]
    pub const fn with_shadow_casting_mode(mut self, shadow_casting_mode: ShadowCastingMode) -> Self {
        self.shadow_casting_mode = shadow_casting_mode;
        self
    }

    /// Whether this surface receives direct shadow maps and screen-space
    /// contact shadows. Cloud shadows, baked lightmaps, probes, and ambient
    /// light are unaffected.
    pub const fn receive_shadows(&self) -> bool {
        self.receive_shadows
    }

    /// Set whether this surface receives direct shadow maps and screen-space
    /// contact shadows. Cloud shadows, baked lightmaps, probes, and ambient
    /// light are unaffected.
    pub fn set_receive_shadows(&mut self, receive_shadows: bool) {
        self.receive_shadows = receive_shadows;
    }

    /// Builder setting [`Self::receive_shadows`].
    #[must_use]
    pub const fn with_receive_shadows(mut self, receive_shadows: bool) -> Self {
        self.receive_shadows = receive_shadows;
        self
    }

    pub const fn global_illumination(&self) -> GlobalIllumination {
        self.global_illumination
    }

    pub const fn lightmap_scale(&self) -> f32 {
        self.lightmap_scale
    }
}

/// Renders a single camera-facing quad at the owning entity's world transform.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, Component)]
#[serde(default)]
#[component(enableable)]
pub struct BillboardRenderer {
    pub(crate) material: MaterialId,
    pub(crate) size: Vector2,
    pub(crate) sort_layer: acacia_app::SortLayer,
    pub(crate) sort_order: acacia_app::SortOrder,
}

impl Default for BillboardRenderer {
    fn default() -> Self {
        Self {
            material: MaterialId(AssetId::NIL),
            size: Vector2::ONE,
            sort_layer: acacia_app::SortLayer::new(0),
            sort_order: acacia_app::SortOrder::new(0),
        }
    }
}

/// Why a value of a [`BillboardRenderer`] was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum BillboardRendererError {
    #[error("a billboard's size must be finite and not negative")]
    InvalidSize,
}

impl BillboardRenderer {
    pub fn material(&self) -> AssetRef<Material> {
        self.material.into()
    }

    pub fn set_material(&mut self, material: AssetRef<Material>) {
        self.material = material.into();
    }

    #[must_use]
    pub fn with_material(mut self, material: AssetRef<Material>) -> Self {
        self.material = material.into();
        self
    }

    pub const fn size(&self) -> Vector2 {
        self.size
    }

    /// Errors, and changes nothing, unless both sides are finite and not
    /// negative.
    pub fn set_size(&mut self, size: Vector2) -> Result<(), BillboardRendererError> {
        if !size.is_finite() || size.x < 0.0 || size.y < 0.0 {
            return Err(BillboardRendererError::InvalidSize);
        }
        self.size = size;
        Ok(())
    }

    /// Errors unless both sides are finite and not negative.
    pub fn with_size(mut self, size: Vector2) -> Result<Self, BillboardRendererError> {
        self.set_size(size)?;
        Ok(self)
    }

    pub const fn sort_layer(&self) -> acacia_app::SortLayer {
        self.sort_layer
    }

    pub fn set_sort_layer(&mut self, sort_layer: acacia_app::SortLayer) {
        self.sort_layer = sort_layer;
    }

    #[must_use]
    pub const fn with_sort_layer(mut self, sort_layer: acacia_app::SortLayer) -> Self {
        self.sort_layer = sort_layer;
        self
    }

    pub const fn sort_order(&self) -> acacia_app::SortOrder {
        self.sort_order
    }

    pub fn set_sort_order(&mut self, sort_order: acacia_app::SortOrder) {
        self.sort_order = sort_order;
    }

    #[must_use]
    pub const fn with_sort_order(mut self, sort_order: acacia_app::SortOrder) -> Self {
        self.sort_order = sort_order;
        self
    }
}

/// GPU cache for the shared unit quad used by single billboard renderers.
#[derive(Default)]
pub struct BillboardQuadGpuMesh {
    mesh: Option<GpuMesh>,
}

impl Resource for BillboardQuadGpuMesh {}

impl BillboardQuadGpuMesh {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get_or_upload(&mut self, gpu: &GpuDevice, buffers: &mut BufferStore) -> Option<&GpuMesh> {
        if self.mesh.is_none() {
            self.mesh = Some(upload_billboard_mesh(gpu, buffers, &unit_quad_vertices()));
        }
        self.mesh.as_ref()
    }
}

fn unit_quad_vertices() -> [SurfaceVertex; 4] {
    [
        SurfaceVertex {
            position: [-0.5, -0.5, 0.0],
            normal: [0.0, 0.0, 1.0],
            uv: [0.0, 1.0],
            color: [1.0; 4],
            tangent: [1.0, 0.0, 0.0, 1.0],
            lightmap_uv: [0.0; 2],
        },
        SurfaceVertex {
            position: [0.5, -0.5, 0.0],
            normal: [0.0, 0.0, 1.0],
            uv: [1.0, 1.0],
            color: [1.0; 4],
            tangent: [1.0, 0.0, 0.0, 1.0],
            lightmap_uv: [0.0; 2],
        },
        SurfaceVertex {
            position: [0.5, 0.5, 0.0],
            normal: [0.0, 0.0, 1.0],
            uv: [1.0, 0.0],
            color: [1.0; 4],
            tangent: [1.0, 0.0, 0.0, 1.0],
            lightmap_uv: [0.0; 2],
        },
        SurfaceVertex {
            position: [-0.5, 0.5, 0.0],
            normal: [0.0, 0.0, 1.0],
            uv: [0.0, 0.0],
            color: [1.0; 4],
            tangent: [1.0, 0.0, 0.0, 1.0],
            lightmap_uv: [0.0; 2],
        },
    ]
}

fn upload_billboard_mesh(gpu: &GpuDevice, buffers: &mut BufferStore, vertices: &[SurfaceVertex]) -> GpuMesh {
    let vertex_buffer = buffers.create_init(
        gpu,
        "billboard_vertex",
        bytemuck::cast_slice(vertices),
        BufferUsages::VERTEX,
    );
    let indices = billboard_indices(vertices.len() / 4);
    let index_buffer = buffers.create_init(
        gpu,
        "billboard_index",
        bytemuck::cast_slice(&indices),
        BufferUsages::INDEX,
    );

    GpuMesh {
        vertex_buffer,
        index_buffer,
        vertex_count: vertices.len() as u32,
        index_count: indices.len() as u32,
        vertex_format: MeshVertexAttributes::PositionNormalUV,
        has_lightmap_uvs: false,
    }
}

fn billboard_indices(quad_count: usize) -> Vec<u32> {
    let mut indices = Vec::with_capacity(quad_count * 6);
    for quad in 0..quad_count as u32 {
        let base = quad * 4;
        indices.extend_from_slice(&[base, base + 1, base + 2, base + 2, base + 3, base]);
    }
    indices
}

#[cfg(test)]
#[path = "tests/components/mod.rs"]
mod tests;
