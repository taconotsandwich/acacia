use super::*;

#[derive(Debug)]
struct Surface;

impl SurfaceSamples for Surface {
    fn sample(&self, _: [f32; 3]) -> (Vector3, Vector3) {
        (Vector3::ZERO, Vector3::UNIT_Y)
    }
    fn gpu_triangles(&self) -> Vec<MeshTriangleGpu> {
        Vec::new()
    }
}

#[test]
fn loaded_surfaces_are_cached_once_and_unresolved_surfaces_are_retried() {
    let server = AssetServer::new();
    let mesh = AssetId::new();
    let mut cache = MeshSampleDataCache::new();
    let mut source = VfxMeshSource {
        geometry: |_, _, _, _| false,
        samples: |_, _| None,
    };
    assert!(cache.get_or_build(&server, mesh, &source).is_none());
    assert!(
        cache.is_empty(),
        "an unresolved mesh must not be cached (retried until Loaded)"
    );
    source.samples = |_, _| Some(Box::new(Surface));
    assert!(cache.get_or_build(&server, mesh, &source).is_some());
    assert_eq!(cache.len(), 1, "mesh sampling data must be cached once");
    assert!(cache.contains(mesh));
    source.samples = |_, _| panic!("a loaded mesh must reuse its sampling data");
    assert!(cache.get_or_build(&server, mesh, &source).is_some());
    assert_eq!(cache.len(), 1, "mesh sampling data must be cached once");
}
