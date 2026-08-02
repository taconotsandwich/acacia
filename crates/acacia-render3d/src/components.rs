use acacia_core::{AssetId, Resource};
use acacia_ecs::Component;
use acacia_gpu::{BufferStore, BufferUsages, GpuDevice};
use acacia_loader::Handle;
use acacia_mesh::{Mesh, SurfaceVertex, VertexFormat};
use acacia_node::DescriptorField;
use glam::Vec2;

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
    name = "MeshFilter3D",
    category = Rendering,
    dimension = Requires3D
)]
pub struct MeshFilter {
    #[node_component(rename = "Mesh")]
    pub mesh: Handle<Mesh>,
    /// LOD mesh alternatives, ordered highest to lowest detail.
    /// If empty, only `mesh` is used (no LOD switching). The LOD bridge fills
    /// this from the mesh asset, so it is derived state and never authored.
    #[node_component(skip)]
    pub lod_meshes: Vec<Handle<Mesh>>,
}

impl Component for MeshFilter {
    fn name() -> &'static str {
        "MeshFilter3D"
    }
}

impl MeshFilter {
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
#[derive(Debug, Clone, acacia_node::NodeComponent)]
#[node_component(
    key = "acacia.render3d.MeshRenderer3D",
    name = "MeshRenderer3D",
    category = Rendering,
    dimension = Requires3D
)]
pub struct MeshRenderer {
    #[node_component(rename = "Material")]
    pub material: MaterialId,
    #[node_component(rename = "Enabled", default = true)]
    pub enabled: bool,
    #[node_component(rename = "SortLayer")]
    pub sort_layer: u8,
    #[node_component(rename = "SortOrder")]
    pub sort_order: u16,
    #[node_component(rename = "CastsShadows", default = true)]
    pub casts_shadows: bool,
}

impl Component for MeshRenderer {
    fn name() -> &'static str {
        "MeshRenderer3D"
    }
}

impl Default for MeshRenderer {
    fn default() -> Self {
        Self {
            material: MaterialId(AssetId::new()),
            enabled: true,
            sort_layer: 0,
            sort_order: 0,
            casts_shadows: true,
        }
    }
}

/// Renders a single camera-facing quad at the owning entity's world transform.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct BillboardRenderer {
    pub material: MaterialId,
    pub enabled: bool,
    pub size: Vec2,
    pub sort_layer: u8,
    pub sort_order: u16,
}

impl Component for BillboardRenderer {
    fn name() -> &'static str {
        "BillboardRenderer3D"
    }
}

impl Default for BillboardRenderer {
    fn default() -> Self {
        Self {
            material: MaterialId(AssetId::new()),
            enabled: true,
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

    pub fn get_or_upload(
        &mut self,
        gpu: &GpuDevice,
        buffers: &mut BufferStore,
    ) -> Option<&GpuMesh> {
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
        },
        SurfaceVertex {
            position: [0.5, -0.5, 0.0],
            normal: [0.0, 0.0, 1.0],
            uv: [1.0, 1.0],
            color: [1.0; 4],
            tangent: [1.0, 0.0, 0.0, 1.0],
        },
        SurfaceVertex {
            position: [0.5, 0.5, 0.0],
            normal: [0.0, 0.0, 1.0],
            uv: [1.0, 0.0],
            color: [1.0; 4],
            tangent: [1.0, 0.0, 0.0, 1.0],
        },
        SurfaceVertex {
            position: [-0.5, 0.5, 0.0],
            normal: [0.0, 0.0, 1.0],
            uv: [0.0, 0.0],
            color: [1.0; 4],
            tangent: [1.0, 0.0, 0.0, 1.0],
        },
    ]
}

fn upload_billboard_mesh(
    gpu: &GpuDevice,
    buffers: &mut BufferStore,
    vertices: &[SurfaceVertex],
) -> GpuMesh {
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
        vertex_format: VertexFormat::PositionNormalUv,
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
mod tests {
    use super::*;
    use acacia_mesh::BoundingBox;

    fn mesh_handle_with_indices(index_count: usize) -> Handle<Mesh> {
        let mesh = Mesh {
            positions: vec![[0.0, 0.0, 0.0]],
            normals: Vec::new(),
            uvs: Vec::new(),
            uv_sets: Vec::new(),
            colors: Vec::new(),
            tangents: Vec::new(),
            indices: vec![0; index_count],
            bounds: BoundingBox {
                min: [0.0, 0.0, 0.0],
                max: [0.0, 0.0, 0.0],
            },
            vertex_format: VertexFormat::Position,
            lods: Vec::new(),
        };
        let handle = Handle::new(AssetId::new());
        handle.set_loading();
        handle.set_loaded(mesh);
        handle
    }

    #[test]
    fn lod_mesh_selects_indexed_lod_when_in_range() {
        let filter = MeshFilter {
            mesh: mesh_handle_with_indices(3),
            lod_meshes: vec![
                mesh_handle_with_indices(30),
                mesh_handle_with_indices(60),
                mesh_handle_with_indices(90),
            ],
        };
        assert_eq!(filter.lod_mesh(0).get().unwrap().index_count(), 30);
        assert_eq!(filter.lod_mesh(1).get().unwrap().index_count(), 60);
        assert_eq!(filter.lod_mesh(2).get().unwrap().index_count(), 90);
    }

    #[test]
    fn lod_mesh_falls_back_to_primary_when_empty() {
        let filter = MeshFilter {
            mesh: mesh_handle_with_indices(3),
            lod_meshes: Vec::new(),
        };
        assert_eq!(filter.lod_mesh(0).get().unwrap().index_count(), 3);
        assert_eq!(filter.lod_mesh(5).get().unwrap().index_count(), 3);
    }

    #[test]
    fn lod_mesh_falls_back_to_primary_when_out_of_range() {
        let filter = MeshFilter {
            mesh: mesh_handle_with_indices(3),
            lod_meshes: vec![mesh_handle_with_indices(30)],
        };
        assert_eq!(filter.lod_mesh(0).get().unwrap().index_count(), 30);
        assert_eq!(filter.lod_mesh(1).get().unwrap().index_count(), 3);
    }

    #[test]
    fn component_names_match_3d_public_api() {
        assert_eq!(MeshFilter::name(), "MeshFilter3D");
        assert_eq!(MeshRenderer::name(), "MeshRenderer3D");
        assert_eq!(BillboardRenderer::name(), "BillboardRenderer3D");
    }

    #[test]
    fn billboard_indices_expand_per_quad() {
        assert_eq!(
            billboard_indices(2),
            vec![0, 1, 2, 2, 3, 0, 4, 5, 6, 6, 7, 4]
        );
    }
}
