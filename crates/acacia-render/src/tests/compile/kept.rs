use super::*;

/// The passes that survive, by name, in registration order.
fn live(graph: &RenderGraph, compiled: &CompiledGraph) -> Vec<String> {
    let mut live: Vec<_> = compiled.live_passes.iter().map(|id| id.0).collect();
    live.sort_unstable();
    live.into_iter()
        .map(|id| graph.passes[id as usize].name.clone())
        .collect()
}

/// Add passes drawing `hdr` to the output, `swap`.
fn add_tonemapped(graph: &mut RenderGraph) {
    graph.add_pass("scene", |b| {
        b.write_color("hdr", acacia_gpu::TextureFormat::Rgba16Float);
    });
    graph.import_texture("swap", TextureHandle::PLACEHOLDER);
    graph.add_pass("tonemap", |b| {
        b.read("hdr");
        b.write_to("swap");
    });
    graph.set_output("swap");
}

#[test]
fn a_kept_pass_runs_with_what_it_reads_though_nothing_reads_its_result() {
    let mut graph = RenderGraph::new(64, 64);
    add_tonemapped(&mut graph);
    graph.add_compute_pass("downsample", |b| {
        b.read("hdr");
        b.write_color_fixed("luminance", acacia_gpu::TextureFormat::R32Float, 16, 16);
    });
    graph.add_compute_pass("histogram", |b| {
        b.read("luminance");
        b.write_buffer("histogram", acacia_gpu::BufferUsages::STORAGE, 1024);
        b.keep();
    });
    // Writes a buffer the graph does not know, so it declares nothing.
    graph.add_compute_pass("readback", |b| {
        b.keep();
    });
    graph.add_compute_pass("unkept", |_| {});

    let compiled = graph.compile().unwrap();

    assert_eq!(
        live(&graph, &compiled),
        ["scene", "tonemap", "downsample", "histogram", "readback"]
    );
    assert_eq!(compiled.pass_order.len(), 5);
}

#[test]
fn a_kept_texture_keeps_its_writers_though_nothing_reads_it() {
    let mut graph = RenderGraph::new(64, 64);
    add_tonemapped(&mut graph);
    graph.add_pass("history", |b| {
        b.read("hdr");
        b.write_color("history", acacia_gpu::TextureFormat::Rgba16Float);
    });
    graph.keep_texture("history");

    let compiled = graph.compile().unwrap();

    assert_eq!(live(&graph, &compiled), ["scene", "tonemap", "history"]);
}

#[test]
fn what_a_graph_keeps_is_part_of_its_compiled_form() {
    let mut graph = RenderGraph::new(64, 64);
    // Rebuild the graph with a readback pass and a history texture nothing
    // reads, keeping what is asked, and compile it.
    let mut compile = |keep_readback: bool, keep_history: bool| {
        graph.clear();
        add_tonemapped(&mut graph);
        graph.add_compute_pass("readback", |b| {
            if keep_readback {
                b.keep();
            }
        });
        graph.add_pass("history", |b| {
            b.read("hdr");
            b.write_color("history", acacia_gpu::TextureFormat::Rgba16Float);
        });
        if keep_history {
            graph.keep_texture("history");
        }
        graph
            .compile_cached()
            .map(|compiled| live(&graph, &compiled))
    };

    assert_eq!(
        compile(true, true).unwrap(),
        ["scene", "tonemap", "readback", "history"]
    );
    assert_eq!(
        compile(false, true).unwrap(),
        ["scene", "tonemap", "history"]
    );
    assert!(matches!(
        compile(false, false),
        Err(RenderGraphError::OrphanWriter { pass, resource })
            if pass == "history" && resource == "history"
    ));
}
