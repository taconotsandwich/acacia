use super::*;

fn graph_with_side_effect(kind: crate::pass::PassKind, enabled: bool) -> RenderGraph {
    let mut graph = RenderGraph::new(64, 64);
    graph.add_compute_pass("inputs", |b| {
        b.write_color("depth", acacia_gpu::TextureFormat::R32Float);
        b.write_buffer("data", acacia_gpu::BufferUsages::STORAGE, 16);
    });
    graph.add_pass("before", |b| {
        b.write_color("color", acacia_gpu::TextureFormat::Rgba8Unorm);
    });
    let setup = |b: &mut crate::PassBuilder<'_>| {
        b.read("depth");
        b.read_buffer("data");
        if enabled {
            b.set_side_effect();
        }
    };
    match kind {
        crate::pass::PassKind::Render => graph.add_pass("external_write", setup),
        crate::pass::PassKind::Compute => graph.add_compute_pass("external_write", setup),
    };
    graph.add_pass("after", |b| {
        b.write_color("color", acacia_gpu::TextureFormat::Rgba8Unorm);
    });
    graph.set_output("color");
    graph
}

#[test]
fn side_effects_keep_inputs_live_and_order_external_accesses() {
    for kind in [
        crate::pass::PassKind::Render,
        crate::pass::PassKind::Compute,
    ] {
        let graph = graph_with_side_effect(kind, true);
        let compiled = graph.compile().unwrap();
        assert_eq!(
            crate::debug::compiled_pass_names(&graph, &compiled),
            ["inputs", "before", "external_write", "after"]
        );
        assert_eq!(
            compiled.recording_schedule.initial_dependencies,
            [0, 0, 2, 2]
        );
        assert_eq!(
            compiled.recording_schedule.dependents,
            [vec![2], vec![2, 3], vec![3], vec![]]
        );
        for name in ["depth", "data"] {
            assert_eq!(
                compiled.resource_lifetimes[&graph.resource_names[name]],
                ResourceLifetime {
                    first_use: 0,
                    last_use: 2
                }
            );
        }
    }
}

#[test]
fn ordinary_read_only_passes_and_their_inputs_are_pruned() {
    for kind in [
        crate::pass::PassKind::Render,
        crate::pass::PassKind::Compute,
    ] {
        let graph = graph_with_side_effect(kind, false);
        let compiled = graph.compile().unwrap();
        assert_eq!(
            crate::debug::compiled_pass_names(&graph, &compiled),
            ["before", "after"]
        );
    }
}

#[test]
fn side_effect_declaration_invalidates_the_compiled_cache() {
    let mut graph = graph_with_side_effect(crate::pass::PassKind::Compute, false);
    let before = graph.compile_cached().unwrap();
    graph.passes[2].has_side_effects = true;
    let after = graph.compile_cached().unwrap();
    assert!(!Arc::ptr_eq(&before, &after));
    assert_eq!(before.pass_order.len(), 2);
    assert_eq!(after.pass_order.len(), 4);
    assert!(Arc::ptr_eq(&after, &graph.compile_cached().unwrap()));
}

#[test]
fn side_effects_without_reads_or_tracked_outputs_remain_live() {
    let mut graph = RenderGraph::new(64, 64);
    graph.add_compute_pass("external_only", |b| b.set_side_effect());
    graph.add_pass("output", |b| {
        b.write_color("color", acacia_gpu::TextureFormat::Rgba8Unorm);
    });
    graph.set_output("color");
    let compiled = graph.compile().unwrap();
    assert_eq!(
        crate::debug::compiled_pass_names(&graph, &compiled),
        ["external_only", "output"]
    );
}
