use super::*;

fn names(graph: &RenderGraph, compiled: &CompiledGraph) -> Vec<String> {
    compiled
        .pass_order
        .iter()
        .map(|id| graph.passes[id.0 as usize].name.clone())
        .collect()
}

#[test]
fn a_frame_graph_keeps_every_pass_though_nothing_reads_what_they_write() {
    let mut graph = RenderGraph::frame_scoped(64, 64);
    graph.import_texture("shadow_atlas", TextureHandle::PLACEHOLDER);
    graph.add_pass("local_shadows", |b| {
        b.write_to("shadow_atlas");
    });
    graph.add_compute_pass("transmittance_lut", |b| {
        b.write_color_fixed(
            "transmittance",
            acacia_gpu::TextureFormat::Rgba16Float,
            8,
            8,
        );
    });
    graph.add_compute_pass("upload", |_| {});
    graph.import_texture("sky_cube", TextureHandle::PLACEHOLDER);
    graph.add_pass("capture_sky", |b| {
        b.read("transmittance");
        b.write_to("sky_cube");
    });

    let compiled = graph.compile().unwrap();

    assert_eq!(
        names(&graph, &compiled),
        [
            "local_shadows",
            "transmittance_lut",
            "upload",
            "capture_sky"
        ]
    );
    assert_eq!(compiled.live_passes.len(), 4);
}

#[test]
fn a_cleared_frame_graph_stays_a_frame_graph() {
    let mut graph = RenderGraph::frame_scoped(64, 64);
    graph.add_compute_pass("upload", |_| {});
    graph.clear();
    graph.add_compute_pass("upload", |_| {});

    assert!(graph.is_frame_scoped());
    assert_eq!(graph.compile().unwrap().pass_order.len(), 1);
    assert!(!RenderGraph::new(64, 64).is_frame_scoped());
}
