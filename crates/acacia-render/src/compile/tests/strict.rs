use super::*;

// --- Compile tests (orphan-writer detection) ---

#[test]
fn compile_passes_when_no_orphans() {
    // The simple chain has no dropped passes.
    let graph = simple_chain();
    let compiled = graph.compile().unwrap();
    assert_eq!(compiled.pass_order.len(), 3);
}

#[test]
fn compile_reports_orphan_writer_for_dropped_pass() {
    // `unused` writes `nobody_reads_this` -- nothing reads it, so the
    // compile must report the orphan by pass + resource name.
    let mut graph = RenderGraph::new(1920, 1080);
    graph.add_pass("used", |b| {
        b.write_color("color", acacia_gpu::TextureFormat::Rgba8Unorm);
    });
    graph.add_pass("unused", |b| {
        b.write_color("nobody_reads_this", acacia_gpu::TextureFormat::Rgba8Unorm);
    });
    graph.import_texture("swap", TextureHandle::PLACEHOLDER);
    graph.add_pass("composite", |b| {
        b.read("color");
        b.write_to("swap");
    });
    graph.set_output("swap");

    match graph.compile() {
        Err(RenderGraphError::OrphanWriter { pass, resource }) => {
            assert_eq!(pass, "unused");
            assert_eq!(resource, "nobody_reads_this");
        }
        Err(other) => panic!("expected OrphanWriter, got {other:?}"),
        Ok(_) => panic!("compile should reject orphan writer"),
    }
}

#[test]
fn compile_reports_end_of_chain_orphan() {
    // a -> b -> c chain that no live pass consumes. Compile must
    // name the *terminal* orphan (c writing chain_tail), not the first
    // dropped pass -- the terminal resource is what a missing consumer
    // was expected to read.
    let mut graph = RenderGraph::new(1920, 1080);
    graph.add_pass("a", |b| {
        b.write_color("a_out", acacia_gpu::TextureFormat::Rgba8Unorm);
    });
    graph.add_pass("b", |b| {
        b.read("a_out");
        b.write_color("b_out", acacia_gpu::TextureFormat::Rgba16Float);
    });
    graph.add_pass("c", |b| {
        b.read("b_out");
        b.write_color("chain_tail", acacia_gpu::TextureFormat::Rgba16Float);
    });
    graph.import_texture("swap", TextureHandle::PLACEHOLDER);
    graph.add_pass("composite", |b| {
        b.write_to("swap");
    });
    graph.set_output("swap");

    match graph.compile() {
        Err(RenderGraphError::OrphanWriter { pass, resource }) => {
            assert_eq!(pass, "c");
            assert_eq!(resource, "chain_tail");
        }
        Err(other) => panic!("expected OrphanWriter, got {other:?}"),
        Ok(_) => panic!("compile should reject orphan chain"),
    }
}

#[test]
fn compile_allows_terminal_output_writer() {
    // The pass that writes the declared output resource is the chain's
    // terminal writer by design -- compile must not flag it.
    let mut graph = RenderGraph::new(1920, 1080);
    graph.import_texture("swap", TextureHandle::PLACEHOLDER);
    graph.add_pass("only", |b| {
        b.write_to("swap");
    });
    graph.set_output("swap");
    let _ = graph
        .compile()
        .expect("terminal output writer is not an orphan");
}

#[test]
fn overdraw_mixed_with_orphan_is_rejected() {
    let mut graph = RenderGraph::new(1920, 1080);
    graph.add_pass("base", |b| {
        b.write_color("ldr", acacia_gpu::TextureFormat::Rgba8UnormSrgb);
    });
    graph.add_pass("overlay", |b| {
        b.write_color("ldr", acacia_gpu::TextureFormat::Rgba8UnormSrgb);
    });
    graph.add_pass("dead", |b| {
        b.write_color("unused", acacia_gpu::TextureFormat::Rgba8Unorm);
    });
    graph.import_texture("swap", TextureHandle::PLACEHOLDER);
    graph.add_pass("composite", |b| {
        b.read("ldr");
        b.write_to("swap");
    });
    graph.set_output("swap");

    assert!(matches!(
        graph.compile(),
        Err(RenderGraphError::OrphanWriter { pass, resource })
            if pass == "dead" && resource == "unused"
    ));
}
