use acacia_core::{AssetId, Resource};
use acacia_ecs::{Component, ComponentClone};
use acacia_gpu::{BufferStore, GpuDevice};
use acacia_loader::Handle;
use acacia_mesh::{Mesh, MeshVertexAttributes, SurfaceVertex};
use acacia_node::DescriptorField;
use acacia_rhi::BufferUsages;
use glam::Vec2;

use crate::GlobalIllumination;
use crate::gpu_mesh::GpuMesh;

/// Identifies a material. Wraps `AssetId` (UUID v4) for stable serialization.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct MaterialId(pub AssetId);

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

/// References a Mesh asset for rendering.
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
    /// Coarser alternatives to `mesh`, ordered highest to lowest detail, one
    /// per entry of the mesh asset's LOD table: LOD level `L + 1` draws
    /// `lod_meshes[L]`, and level 0 draws `mesh`. If empty, only `mesh` is
    /// used (no LOD switching). The LOD bridge fills this from the mesh
    /// asset, so it is derived state and never authored.
    #[node_component(skip)]
    pub(crate) lod_meshes: Vec<Handle<Mesh>>,
}

impl Component for MeshFilter {
    const CLONE: ComponentClone<Self> = ComponentClone::copy();

    fn name() -> &'static str {
        "MeshFilter"
    }
}

impl MeshFilter {
    pub fn new(mesh: Handle<Mesh>) -> Self {
        Self {
            mesh,
            lod_meshes: Vec::new(),
        }
    }

    pub fn mesh(&self) -> &Handle<Mesh> {
        &self.mesh
    }

    pub fn set_mesh(&mut self, mesh: Handle<Mesh>) {
        self.mesh = mesh;
    }

    #[must_use]
    pub fn with_mesh(mut self, mesh: Handle<Mesh>) -> Self {
        self.mesh = mesh;
        self
    }

    pub fn lod_meshes(&self) -> &[Handle<Mesh>] {
        &self.lod_meshes
    }

    pub fn set_lod_meshes(&mut self, lod_meshes: Vec<Handle<Mesh>>) {
        self.lod_meshes = lod_meshes;
    }

    #[must_use]
    pub fn with_lod_meshes(mut self, lod_meshes: Vec<Handle<Mesh>>) -> Self {
        self.lod_meshes = lod_meshes;
        self
    }

    /// Resolve the mesh handle for a selected LOD `level`.
    ///
    /// Level 0 is the primary `mesh` and level `L` is `lod_meshes[L - 1]`,
    /// matching the range `lod_select_system` produces
    /// (`0..=lod_meshes.len()`). Falls back to the primary `mesh` when `level`
    /// is out of range, so the common (no-LOD) case keeps drawing `mesh`.
    pub fn lod_mesh(&self, level: u8) -> &Handle<Mesh> {
        usize::from(level)
            .checked_sub(1)
            .and_then(|index| self.lod_meshes.get(index))
            .unwrap_or(&self.mesh)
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
    #[node_component(rename = "CastsShadows", default = true)]
    pub(crate) casts_shadows: bool,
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
            casts_shadows: true,
            global_illumination: GlobalIllumination::ProbeVolumes,
            lightmap_scale: 1.0,
        }
    }
}

impl MeshRenderer {
    pub const fn material(&self) -> MaterialId {
        self.material
    }

    pub fn set_material(&mut self, material: MaterialId) {
        self.material = material;
    }

    #[must_use]
    pub const fn with_material(mut self, material: MaterialId) -> Self {
        self.material = material;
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

    pub const fn casts_shadows(&self) -> bool {
        self.casts_shadows
    }

    pub fn set_casts_shadows(&mut self, casts_shadows: bool) {
        self.casts_shadows = casts_shadows;
    }

    #[must_use]
    pub const fn with_casts_shadows(mut self, casts_shadows: bool) -> Self {
        self.casts_shadows = casts_shadows;
        self
    }

    pub const fn global_illumination(&self) -> GlobalIllumination {
        self.global_illumination
    }

    pub fn set_global_illumination(&mut self, global_illumination: GlobalIllumination) {
        self.global_illumination = global_illumination;
    }

    #[must_use]
    pub const fn with_global_illumination(mut self, global_illumination: GlobalIllumination) -> Self {
        self.global_illumination = global_illumination;
        self
    }

    pub const fn lightmap_scale(&self) -> f32 {
        self.lightmap_scale
    }

    pub fn set_lightmap_scale(&mut self, lightmap_scale: f32) {
        self.lightmap_scale = lightmap_scale;
    }

    #[must_use]
    pub const fn with_lightmap_scale(mut self, lightmap_scale: f32) -> Self {
        self.lightmap_scale = lightmap_scale;
        self
    }
}

/// Renders a single camera-facing quad at the owning entity's world transform.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, Component)]
#[serde(default)]
#[component(enableable)]
pub struct BillboardRenderer {
    pub(crate) material: MaterialId,
    pub(crate) size: Vec2,
    pub(crate) sort_layer: acacia_app::SortLayer,
    pub(crate) sort_order: acacia_app::SortOrder,
}

impl Default for BillboardRenderer {
    fn default() -> Self {
        Self {
            material: MaterialId(AssetId::NIL),
            size: Vec2::ONE,
            sort_layer: acacia_app::SortLayer::new(0),
            sort_order: acacia_app::SortOrder::new(0),
        }
    }
}

impl BillboardRenderer {
    pub const fn material(&self) -> MaterialId {
        self.material
    }

    pub fn set_material(&mut self, material: MaterialId) {
        self.material = material;
    }

    #[must_use]
    pub const fn with_material(mut self, material: MaterialId) -> Self {
        self.material = material;
        self
    }

    pub const fn size(&self) -> Vec2 {
        self.size
    }

    pub fn set_size(&mut self, size: Vec2) {
        self.size = size;
    }

    #[must_use]
    pub const fn with_size(mut self, size: Vec2) -> Self {
        self.size = size;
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
