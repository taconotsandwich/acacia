use super::*;
use acacia_ecs::World;
use acacia_render::engine::{NativeRenderFeature, RhiRenderGraph};

#[test]
fn feature_metadata_is_stable() {
    let feature = AcaciaSkinnedMeshDeformFeature;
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
    let mut graph = RhiRenderGraph::new(1, 1);
    acacia_render::engine::run_feature_passes(&AcaciaSkinnedMeshDeformFeature, &mut graph, &world);
    assert_eq!(graph.pass_count(), 0);
}

#[test]
fn compute_workgroup_count_rounds_up_by_sixty_four() {
    assert_eq!(workgroup_count(0), 0);
    assert_eq!(workgroup_count(1), 1);
    assert_eq!(workgroup_count(64), 1);
    assert_eq!(workgroup_count(65), 2);
}

#[test]
fn deform_pass_plan_and_graph_passes_chain_deform_into_surface_frame() {
    let empty = plan_deform_passes(0, 0);
    assert!(!empty.run_deform);
    assert!(!empty.run_surface);
    let mut graph = RhiRenderGraph::new(1, 1);
    add_deform_passes(&mut graph, empty, |_| {}, |_| {});
    assert_eq!(graph.pass_count(), 0);

    let deform_only = plan_deform_passes(2, 0);
    assert!(deform_only.run_deform);
    assert!(!deform_only.run_surface);
    assert_eq!(deform_only.deform_output, SKINNED_DEFORMATION_READY);
    let mut graph = RhiRenderGraph::new(1, 1);
    add_deform_passes(&mut graph, deform_only, |_| {}, |_| {});
    assert_eq!(graph.pass_count(), 1);
    let pass = graph.pass(0).unwrap();
    assert_eq!(pass.name(), "skinned_mesh_deform");
    let ready = graph.resource_id(SKINNED_DEFORMATION_READY).unwrap();
    assert_eq!(pass.buffer_writes(), &[ready]);

    let surface_only = plan_deform_passes(0, 1);
    assert!(!surface_only.run_deform);
    assert!(surface_only.run_surface);
    let mut graph = RhiRenderGraph::new(1, 1);
    add_deform_passes(&mut graph, surface_only, |_| {}, |_| {});
    assert_eq!(graph.pass_count(), 1);
    let pass = graph.pass(0).unwrap();
    assert_eq!(pass.name(), "mesh_surface_frame");
    assert!(pass.buffer_reads().is_empty());
    let ready = graph.resource_id(SKINNED_DEFORMATION_READY).unwrap();
    assert_eq!(pass.buffer_writes(), &[ready]);

    let both = plan_deform_passes(1, 1);
    assert!(both.run_deform);
    assert!(both.run_surface);
    assert_eq!(both.deform_output, DEFORMED_POSITIONS);
    let mut graph = RhiRenderGraph::new(1, 1);
    add_deform_passes(&mut graph, both, |_| {}, |_| {});
    assert_eq!(graph.pass_count(), 2);
    let intermediate = graph.resource_id(DEFORMED_POSITIONS).unwrap();
    let ready = graph.resource_id(SKINNED_DEFORMATION_READY).unwrap();
    assert_eq!(graph.pass(0).unwrap().buffer_writes(), &[intermediate]);
    assert_eq!(graph.pass(1).unwrap().buffer_reads(), &[intermediate]);
    assert_eq!(graph.pass(1).unwrap().buffer_writes(), &[ready]);
}
