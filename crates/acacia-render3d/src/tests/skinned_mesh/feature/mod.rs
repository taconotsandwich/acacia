use super::*;

#[test]
fn feature_metadata_is_stable() {
    let feature = SkinnedMeshDeformFeature;
    assert_eq!(feature.id(), "acacia::skinned_mesh_deform");
    assert_eq!(feature.name(), "Skinned Mesh Deformation");
    assert_eq!(
        feature.description(),
        "Deforms skinned and morphed mesh vertices on the GPU"
    );
    assert!(feature.requires().is_empty());
    assert_eq!(
        feature.produces(),
        vec![PipelineSlot::Buffer(SKINNED_DEFORMATION_READY.into())]
    );
}

#[test]
fn no_pending_deformation_adds_no_pass() {
    let world = World::new();
    let mut graph = RenderGraph::new(1, 1);
    SkinnedMeshDeformFeature.build(&mut graph, &world);
    assert_eq!(graph.pass_count(), 0);
}
