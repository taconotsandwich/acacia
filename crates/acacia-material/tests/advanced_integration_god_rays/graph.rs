use super::*;

fn build_graph_with_volumetric_consumer() -> RenderGraph {
    let mut graph = RenderGraph::new(320, 180);
    let world = World::new();

    GBufferFeature.build(&mut graph, &world);

    // Volumetric_scatter reads light_buffer. Provide a producer for it so the
    // scatter pass is wired in.
    graph.add_compute_pass("light_cull", |b| {
        b.write_buffer("light_buffer", wgpu::BufferUsages::STORAGE, 4096);
    });

    VolumetricFeature::with_config(VolumetricConfig::default()).build(&mut graph, &world);
    DeferredLightingFeature.build(&mut graph, &world);
    graph.set_output("hdr");
    graph
}

#[test]
fn volumetric_passes_present_when_enabled_with_consumer() {
    let graph = build_graph_with_volumetric_consumer();
    let compiled = graph.compile().expect("graph should compile");
    let names = compiled_pass_names(&graph, &compiled);

    assert!(
        names.contains(&"volumetric_scatter"),
        "volumetric_scatter missing from compiled graph: {names:?}"
    );
    assert!(
        names.contains(&"volumetric_integrate"),
        "volumetric_integrate missing from compiled graph: {names:?}"
    );

    let scatter_pos = names
        .iter()
        .position(|&n| n == "volumetric_scatter")
        .expect("scatter index");
    let integrate_pos = names
        .iter()
        .position(|&n| n == "volumetric_integrate")
        .expect("integrate index");
    assert!(
        scatter_pos < integrate_pos,
        "scatter ({scatter_pos}) must precede integrate ({integrate_pos}) in compiled order"
    );
}

// -- GPU-driven god-rays property test ---------------------------------------
