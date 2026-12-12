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
    key = "acacia.render3d.MeshFilter3D",
    icon = acacia_node::EditorIcons::CUBE,
    category = Rendering,
    dimension = Requires3D
)]
pub struct MeshFilter3D {
    #[node_component(rename = "Mesh")]
    pub mesh: Handle<Mesh>,
    /// LOD mesh alternatives, ordered highest to lowest detail.
    /// If empty, only `mesh` is used (no LOD switching). The LOD bridge fills
    /// this from the mesh asset, so it is derived state and never authored.
    #[node_component(skip)]
    pub lod_meshes: Vec<Handle<Mesh>>,
}

impl Component for MeshFilter3D {
    const CLONE: ComponentClone<Self> = ComponentClone::copy();

    fn name() -> &'static str {
        "MeshFilter3D"
    }
}

impl MeshFilter3D {
    /// Resolve the mesh handle for a selected LOD `level`.
    ///
    /// `level` indexes `lod_meshes` directly, matching the range
    /// `lod_select_system` produces (`0..lod_meshes.len()`). Falls back to the
    /// primary `mesh` when `lod_meshes` is empty or `level` is out of range, so
    /// the common (no-LOD) case keeps drawing `mesh`.
    pub fn lod_mesh(&self, level: u8) -> &Handle<Mesh> {
        self.lod_meshes.get(level as usize).unwrap_or(&self.mesh)
    }
}

/// Controls how an entity's mesh is rendered.
#[derive(Debug, Clone, acacia_node::NodeComponent, Component)]
#[node_component(
    key = "acacia.render3d.MeshRenderer3D",
    icon = acacia_node::EditorIcons::CUBE,
    category = Rendering,
    dimension = Requires3D
)]
#[component(enableable)]
pub struct MeshRenderer3D {
    #[node_component(rename = "Material")]
    pub material: MaterialId,
    #[node_component(rename = "SortLayer")]
    pub sort_layer: u8,
    #[node_component(rename = "SortOrder")]
    pub sort_order: u16,
    #[node_component(rename = "CastsShadows", default = true)]
    pub casts_shadows: bool,
    #[node_component(rename = "GlobalIllumination")]
    pub global_illumination: GlobalIllumination,
    #[node_component(rename = "LightmapScale", default = 1.0)]
    pub lightmap_scale: f32,
}

impl Default for MeshRenderer3D {
    fn default() -> Self {
        Self {
            material: MaterialId(AssetId::new()),
            sort_layer: 0,
            sort_order: 0,
            casts_shadows: true,
            global_illumination: GlobalIllumination::ProbeVolumes,
            lightmap_scale: 1.0,
        }
    }
}

/// Renders a single camera-facing quad at the owning entity's world transform.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, Component)]
#[component(enableable)]
pub struct BillboardRenderer {
    pub material: MaterialId,
    pub size: Vec2,
    pub sort_layer: u8,
    pub sort_order: u16,
}

impl Default for BillboardRenderer {
    fn default() -> Self {
        Self {
            material: MaterialId(AssetId::NIL),
            size: Vec2::ONE,
            sort_layer: 0,
            sort_order: 0,
        }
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
        vertex_format: MeshVertexAttributes::PositionNormalUv,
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
