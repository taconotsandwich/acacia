use acacia_core::AssetId;
use acacia_gpu::BufferStore;
use acacia_loader::Handle;
use acacia_mesh::{BoundingBox, Mesh, VertexFormat};

use crate::gpu_mesh::MeshGpuStore;

fn loaded_triangle(uv_sets: Vec<Vec<[f32; 2]>>) -> Handle<Mesh> {
    let mesh = Mesh {
        positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
        normals: vec![[0.0, 0.0, 1.0]; 3],
        uvs: uv_sets.first().cloned().unwrap_or_default(),
        uv_sets,
        colors: Vec::new(),
        tangents: Vec::new(),
        indices: vec![0, 1, 2],
        bounds: BoundingBox {
            min: [0.0, 0.0, 0.0],
            max: [1.0, 1.0, 0.0],
        },
        vertex_format: VertexFormat::PositionNormalUv,
        lods: Vec::new(),
    };
    let handle = Handle::new(AssetId::new());
    handle.set_loading();
    handle.set_loaded(mesh);
    handle
}

#[test]
fn lightmap_uvs_upload_in_the_canonical_surface_stream() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut buffers = BufferStore::new();
    let mut store = MeshGpuStore::new();
    let material = vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]];
    let lightmap = vec![[0.25, 0.5], [0.75, 0.5], [0.25, 1.0]];
    let lit = loaded_triangle(vec![material.clone(), lightmap.clone()]);
    let plain = loaded_triangle(vec![material]);

    let stream = store
        .get_or_upload(&lit, &gpu, &mut buffers)
        .expect("a loaded mesh uploads")
        .vertex_buffer;
    let buffer = buffers.get(stream).expect("the vertex buffer is live");
    let expected = lit.get().expect("loaded mesh").interleaved_vertex_data();
    let bytes = pollster::block_on(gpu.read_buffer(buffer, 0..expected.len() as u64, None))
        .expect("the stream reads back");
    assert_eq!(bytes, expected);
    let vertices = bytemuck::cast_slice::<u8, acacia_mesh::SurfaceVertex>(&bytes);
    assert_eq!(
        vertices
            .iter()
            .map(|vertex| vertex.lightmap_uv)
            .collect::<Vec<_>>(),
        lightmap
    );

    let plain_data = plain.get().expect("loaded mesh").surface_vertices();
    assert!(
        plain_data
            .iter()
            .all(|vertex| vertex.lightmap_uv == [0.0; 2])
    );

    assert!(store.remove(lit.id(), &mut buffers));
    assert!(
        buffers.get(stream).is_err(),
        "removing the mesh releases its stream"
    );
}
