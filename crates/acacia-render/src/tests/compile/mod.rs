use super::*;
use acacia_gpu::GpuTextureId;

pub(super) fn simple_chain() -> RhiRenderGraph {
    let mut graph = RhiRenderGraph::new(1920, 1080);
    graph.add_pass("a", |b| {
        b.write_color("color", acacia_rhi::TextureFormat::Rgba8Unorm);
    });
    graph.add_pass("b", |b| {
        b.read("color");
        b.write_color("hdr", acacia_rhi::TextureFormat::Rgba16Float);
    });
    graph.import_texture("swap", GpuTextureId::PLACEHOLDER);
    graph.add_pass("c", |b| {
        b.read("hdr");
        b.write_to("swap");
    });
    graph.set_output("swap");
    graph
}

#[test]
fn linear_chain_order() {
    let graph = simple_chain();
    let compiled = graph.compile().unwrap();
    let names: Vec<&str> = compiled
        .pass_order
        .iter()
        .map(|id| graph.passes[id.0 as usize].name.as_str())
        .collect();
    assert_eq!(names, vec!["a", "b", "c"]);
}

#[test]
fn compile_cached_reuses_identical_rebuilt_graph() {
    let mut graph = simple_chain();
    let first = graph.compile_cached().unwrap();

    graph.clear();
    graph.add_pass("a", |b| {
        b.write_color("color", acacia_rhi::TextureFormat::Rgba8Unorm);
    });
    graph.add_pass("b", |b| {
        b.read("color");
        b.write_color("hdr", acacia_rhi::TextureFormat::Rgba16Float);
    });
    graph.import_texture("swap", GpuTextureId::PLACEHOLDER);
    graph.add_pass("c", |b| {
        b.read("hdr");
        b.write_to("swap");
    });
    graph.set_output("swap");

    let second = graph.compile_cached().unwrap();
    assert!(Arc::ptr_eq(&first, &second));
}

#[test]
fn diamond_dag() {
    let mut graph = RhiRenderGraph::new(1920, 1080);
    // A writes color and depth
    graph.add_pass("a", |b| {
        b.write_color("color", acacia_rhi::TextureFormat::Rgba8Unorm);
        b.write_depth("depth", acacia_rhi::TextureFormat::Depth32Float);
    });
    // B reads color
    graph.add_pass("b", |b| {
        b.read("color");
        b.write_color("b_out", acacia_rhi::TextureFormat::Rgba16Float);
    });
    // C reads depth
    graph.add_pass("c", |b| {
        b.read("depth");
        b.write_color("c_out", acacia_rhi::TextureFormat::Rgba16Float);
    });
    // D reads both B and C outputs
    graph.import_texture("swap", GpuTextureId::PLACEHOLDER);
    graph.add_pass("d", |b| {
        b.read("b_out");
        b.read("c_out");
        b.write_to("swap");
    });
    graph.set_output("swap");

    let compiled = graph.compile().unwrap();
    let names: Vec<&str> = compiled
        .pass_order
        .iter()
        .map(|id| graph.passes[id.0 as usize].name.as_str())
        .collect();

    // A must come first, D must come last, B and C in between
    assert_eq!(names[0], "a");
    assert_eq!(names[3], "d");
    assert!(names[1..3].contains(&"b"));
    assert!(names[1..3].contains(&"c"));

    assert_eq!(compiled.recording_schedule.initial_dependencies, vec![0, 1, 1, 2]);
    assert_eq!(
        compiled.recording_schedule.dependents,
        vec![vec![1, 2], vec![3], vec![3], vec![]]
    );
    assert_eq!(compiled.recording_schedule.maximum_frontier_width, 2);
}

#[test]
fn cycle_detection_via_topological_sort() {
    // Directly test Kahn's algorithm with a cycle: 0 -> 1 -> 0
    let adjacency = vec![vec![1], vec![0]];
    let in_degree = vec![1u32, 1];
    let result = topological_sort(&adjacency, &in_degree, 2);
    assert!(matches!(result, Err(RenderGraphError::CyclicDependency)));
}

#[test]
fn cycle_detection_three_node() {
    // 0 -> 1 -> 2 -> 0
    let adjacency = vec![vec![1], vec![2], vec![0]];
    let in_degree = vec![1u32, 1, 1];
    let result = topological_sort(&adjacency, &in_degree, 3);
    assert!(matches!(result, Err(RenderGraphError::CyclicDependency)));
}

#[test]
fn cycle_in_subgraph_detected() {
    // 0 has no deps (in_degree 0), but 1 -> 2 -> 1 form a cycle
    // Edges: 0->1, 1->2, 2->1. So in_degree: 0=0, 1=2 (from 0,2), 2=1 (from 1)
    let adjacency = vec![vec![1], vec![2], vec![1]];
    let in_degree = vec![0u32, 2, 1];
    let result = topological_sort(&adjacency, &in_degree, 3);
    assert!(matches!(result, Err(RenderGraphError::CyclicDependency)));
}

#[test]
fn single_pass() {
    let mut graph = RhiRenderGraph::new(1920, 1080);
    graph.import_texture("swap", GpuTextureId::PLACEHOLDER);
    graph.add_pass("only", |b| {
        b.write_to("swap");
    });
    graph.set_output("swap");

    let compiled = graph.compile().unwrap();
    assert_eq!(compiled.pass_order.len(), 1);
    assert_eq!(compiled.recording_schedule.maximum_frontier_width, 1);
}

#[test]
fn multiple_independent_passes() {
    let mut graph = RhiRenderGraph::new(1920, 1080);
    graph.add_pass("a", |b| {
        b.write_color("a_out", acacia_rhi::TextureFormat::Rgba8Unorm);
    });
    graph.add_pass("b", |b| {
        b.write_color("b_out", acacia_rhi::TextureFormat::Rgba8Unorm);
    });
    graph.import_texture("swap", GpuTextureId::PLACEHOLDER);
    graph.add_pass("c", |b| {
        b.read("a_out");
        b.read("b_out");
        b.write_to("swap");
    });
    graph.set_output("swap");

    let compiled = graph.compile().unwrap();
    assert_eq!(compiled.pass_order.len(), 3);
    // c must be last
    assert_eq!(compiled.pass_order[2], PassId(2));
    assert_eq!(compiled.recording_schedule.initial_dependencies, vec![0, 0, 2]);
    assert_eq!(compiled.recording_schedule.dependents, vec![vec![2], vec![2], vec![]]);
    assert_eq!(compiled.recording_schedule.maximum_frontier_width, 2);
}

#[test]
fn later_writer_waits_for_all_prior_readers() {
    let mut graph = RhiRenderGraph::new(1920, 1080);
    graph.add_pass("write_first", |b| {
        b.write_color("shared", acacia_rhi::TextureFormat::Rgba8Unorm);
    });
    graph.add_pass("read_left", |b| {
        b.read("shared");
        b.write_color("left", acacia_rhi::TextureFormat::Rgba8Unorm);
    });
    graph.add_pass("read_right", |b| {
        b.read("shared");
        b.write_color("right", acacia_rhi::TextureFormat::Rgba8Unorm);
    });
    graph.add_pass("write_second", |b| {
        b.read("left");
        b.read("right");
        b.write_color("shared", acacia_rhi::TextureFormat::Rgba8Unorm);
    });
    graph.import_texture("swap", GpuTextureId::PLACEHOLDER);
    graph.add_pass("output", |b| {
        b.read("shared");
        b.write_to("swap");
    });
    graph.set_output("swap");

    let compiled = graph.compile().unwrap();
    assert_eq!(compiled.recording_schedule.initial_dependencies, vec![0, 1, 1, 3, 1]);
    assert_eq!(
        compiled.recording_schedule.dependents,
        vec![vec![1, 2, 3], vec![3], vec![3], vec![4], vec![]]
    );
}

#[test]
fn a_later_writer_waits_for_a_reader_whose_result_goes_elsewhere() {
    let mut graph = RhiRenderGraph::new(1920, 1080);
    graph.add_pass("write_first", |b| {
        b.write_color("shared", acacia_rhi::TextureFormat::Rgba8Unorm);
    });
    graph.add_pass("read_shared", |b| {
        b.read("shared");
        b.write_color("side", acacia_rhi::TextureFormat::Rgba8Unorm);
    });
    graph.add_pass("write_second", |b| {
        b.write_color("shared", acacia_rhi::TextureFormat::Rgba8Unorm);
    });
    graph.import_texture("swap", GpuTextureId::PLACEHOLDER);
    graph.add_pass("output", |b| {
        b.read("side");
        b.read("shared");
        b.write_to("swap");
    });
    graph.set_output("swap");

    let compiled = graph.compile().unwrap();
    let names: Vec<&str> = compiled
        .pass_order
        .iter()
        .map(|id| graph.passes[id.0 as usize].name.as_str())
        .collect();
    assert_eq!(names, vec!["write_first", "read_shared", "write_second", "output"]);
    assert_eq!(compiled.recording_schedule.initial_dependencies, vec![0, 1, 2, 2]);
    assert_eq!(
        compiled.recording_schedule.dependents,
        vec![vec![1, 2], vec![2, 3], vec![3], vec![]]
    );
}

#[test]
fn imported_resource_no_writer_edge() {
    let mut graph = RhiRenderGraph::new(1920, 1080);
    graph.import_texture("shadow_atlas", GpuTextureId::PLACEHOLDER);
    graph.add_pass("lighting", |b| {
        b.read("shadow_atlas");
        b.write_color("hdr", acacia_rhi::TextureFormat::Rgba16Float);
    });
    graph.import_texture("swap", GpuTextureId::PLACEHOLDER);
    graph.add_pass("composite", |b| {
        b.read("hdr");
        b.write_to("swap");
    });
    graph.set_output("swap");

    let compiled = graph.compile().unwrap();
    let names: Vec<&str> = compiled
        .pass_order
        .iter()
        .map(|id| graph.passes[id.0 as usize].name.as_str())
        .collect();
    assert_eq!(names, vec!["lighting", "composite"]);
}

#[test]
fn no_output_returns_error() {
    let graph = RhiRenderGraph::new(1920, 1080);
    let result = graph.compile();
    assert!(matches!(result, Err(RenderGraphError::NoOutput)));
}

// --- Dead pass elimination tests ---

#[test]
fn unused_pass_is_rejected() {
    let mut graph = RhiRenderGraph::new(1920, 1080);
    graph.add_pass("used", |b| {
        b.write_color("color", acacia_rhi::TextureFormat::Rgba8Unorm);
    });
    graph.add_pass("unused", |b| {
        b.write_color("nobody_reads_this", acacia_rhi::TextureFormat::Rgba8Unorm);
    });
    graph.import_texture("swap", GpuTextureId::PLACEHOLDER);
    graph.add_pass("composite", |b| {
        b.read("color");
        b.write_to("swap");
    });
    graph.set_output("swap");

    assert!(matches!(
        graph.compile(),
        Err(RenderGraphError::OrphanWriter { pass, resource })
            if pass == "unused" && resource == "nobody_reads_this"
    ));
}

#[test]
fn unused_pass_chain_is_rejected() {
    let mut graph = RhiRenderGraph::new(1920, 1080);
    // A chain of passes: a -> b -> c, but only c writes to output
    // d -> e is an unrelated chain that should be eliminated
    graph.add_pass("a", |b| {
        b.write_color("a_out", acacia_rhi::TextureFormat::Rgba8Unorm);
    });
    graph.add_pass("b", |b| {
        b.read("a_out");
        b.write_color("b_out", acacia_rhi::TextureFormat::Rgba16Float);
    });
    graph.import_texture("swap", GpuTextureId::PLACEHOLDER);
    graph.add_pass("c", |b| {
        b.read("b_out");
        b.write_to("swap");
    });
    // Unrelated chain
    graph.add_pass("d", |b| {
        b.write_color("d_out", acacia_rhi::TextureFormat::Rgba8Unorm);
    });
    graph.add_pass("e", |b| {
        b.read("d_out");
        b.write_color("e_out", acacia_rhi::TextureFormat::Rgba8Unorm);
    });
    graph.set_output("swap");

    assert!(matches!(
        graph.compile(),
        Err(RenderGraphError::OrphanWriter { pass, resource })
            if pass == "e" && resource == "e_out"
    ));
}

#[test]
fn all_connected_passes_survive() {
    let graph = simple_chain();
    let compiled = graph.compile().unwrap();
    assert_eq!(compiled.pass_order.len(), 3);
    assert_eq!(compiled.live_passes.len(), 3);
}

#[test]
fn imported_resources_used_by_live_passes_survive() {
    let mut graph = RhiRenderGraph::new(1920, 1080);
    graph.import_texture("shadow_atlas", GpuTextureId::PLACEHOLDER);
    graph.add_pass("lighting", |b| {
        b.read("shadow_atlas");
        b.write_color("hdr", acacia_rhi::TextureFormat::Rgba16Float);
    });
    graph.import_texture("swap", GpuTextureId::PLACEHOLDER);
    graph.add_pass("composite", |b| {
        b.read("hdr");
        b.write_to("swap");
    });
    graph.set_output("swap");

    let compiled = graph.compile().unwrap();
    // shadow_atlas should have a lifetime (used by live pass)
    let shadow_id = graph.resource_names["shadow_atlas"];
    assert!(compiled.resource_lifetimes.contains_key(&shadow_id));
}

#[test]
fn lifetime_spans_first_write_to_last_read() {
    let graph = simple_chain();
    let compiled = graph.compile().unwrap();

    // "color" is written by pass a (index 0), read by pass b (index 1)
    let color_id = graph.resource_names["color"];
    let lifetime = compiled.resource_lifetimes[&color_id];
    assert_eq!(lifetime.first_use, 0);
    assert_eq!(lifetime.last_use, 1);

    // "hdr" is written by pass b (index 1), read by pass c (index 2)
    let hdr_id = graph.resource_names["hdr"];
    let lifetime = compiled.resource_lifetimes[&hdr_id];
    assert_eq!(lifetime.first_use, 1);
    assert_eq!(lifetime.last_use, 2);
}

#[test]
fn unconsumed_bloom_is_rejected() {
    let mut graph = RhiRenderGraph::new(1920, 1080);
    graph.add_pass("gbuffer", |b| {
        b.write_color("albedo", acacia_rhi::TextureFormat::Rgba8Unorm);
    });
    graph.add_pass("lighting", |b| {
        b.read("albedo");
        b.write_color("hdr", acacia_rhi::TextureFormat::Rgba16Float);
    });
    // Bloom writes bloom_result but nothing reads it
    graph.add_pass("bloom_downsample", |b| {
        b.read("hdr");
        b.write_color_scaled("bloom_result", acacia_rhi::TextureFormat::Rgba16Float, 0.5);
    });
    // Tonemap only reads hdr, not bloom_result
    graph.import_texture("swap", GpuTextureId::PLACEHOLDER);
    graph.add_pass("tonemap", |b| {
        b.read("hdr");
        b.write_to("swap");
    });
    graph.set_output("swap");

    assert!(matches!(
        graph.compile(),
        Err(RenderGraphError::OrphanWriter { pass, resource })
            if pass == "bloom_downsample" && resource == "bloom_result"
    ));
}

/// Resource R is acquired at pass1 (first_use=0) and released after pass2
/// (last_use=1). Pass3 does not use R, so last_use must be strictly less
/// than pass3's index in the compiled order (2). This verifies that dead
/// resource memory can be aliased by subsequent passes.
#[test]
fn resource_lifetime_acquire_release_order() {
    let mut graph = RhiRenderGraph::new(1920, 1080);

    graph.add_pass("pass1", |b| {
        b.write_color("R", acacia_rhi::TextureFormat::Rgba8Unorm);
    });
    graph.add_pass("pass2", |b| {
        b.read("R");
        b.write_color("intermediate", acacia_rhi::TextureFormat::Rgba16Float);
    });
    graph.import_texture("swapchain", GpuTextureId::PLACEHOLDER);
    graph.add_pass("pass3", |b| {
        b.read("intermediate");
        b.write_to("swapchain");
    });
    graph.set_output("swapchain");

    let compiled = graph.compile().unwrap();

    let names: Vec<&str> = compiled
        .pass_order
        .iter()
        .map(|id| graph.passes[id.0 as usize].name.as_str())
        .collect();
    assert_eq!(names, vec!["pass1", "pass2", "pass3"], "unexpected pass order");

    let pass1_idx = names.iter().position(|&n| n == "pass1").unwrap();
    let pass2_idx = names.iter().position(|&n| n == "pass2").unwrap();
    let pass3_idx = names.iter().position(|&n| n == "pass3").unwrap();

    let r_id = graph.resource_names["R"];
    let lifetime = compiled.resource_lifetimes[&r_id];

    assert_eq!(lifetime.first_use, pass1_idx, "R must be acquired at pass1");
    assert_eq!(lifetime.last_use, pass2_idx, "R must be released after pass2");
    assert!(
        lifetime.last_use < pass3_idx,
        "R must not be held through pass3 (last_use={}, pass3_idx={})",
        lifetime.last_use,
        pass3_idx,
    );
}

/// An enabled bloom pass must be consumed. If bloom is disabled, its pass
/// must not be registered at all.
#[test]
fn conditional_pass_exclusion() {
    let make_graph = |include_bloom: bool| -> RhiRenderGraph {
        let mut graph = RhiRenderGraph::new(1920, 1080);
        graph.add_pass("gbuffer", |b| {
            b.write_color("albedo", acacia_rhi::TextureFormat::Rgba8Unorm);
        });
        graph.add_pass("lighting", |b| {
            b.read("albedo");
            b.write_color("hdr", acacia_rhi::TextureFormat::Rgba16Float);
        });
        if include_bloom {
            graph.add_pass("bloom_downsample", |b| {
                b.read("hdr");
                b.write_color_scaled("bloom_result", acacia_rhi::TextureFormat::Rgba16Float, 0.5);
            });
        }
        graph.import_texture("swapchain", GpuTextureId::PLACEHOLDER);
        graph.add_pass("tonemap", |b| {
            b.read("hdr");
            if include_bloom {
                b.read("bloom_result");
            }
            b.write_to("swapchain");
        });
        graph.set_output("swapchain");
        graph
    };

    let graph_with = make_graph(true);
    let compiled_with = graph_with.compile().unwrap();
    let names_with: Vec<&str> = compiled_with
        .pass_order
        .iter()
        .map(|id| graph_with.passes[id.0 as usize].name.as_str())
        .collect();
    assert!(
        names_with.contains(&"bloom_downsample"),
        "bloom_downsample must be live when tonemap reads bloom_result"
    );
    let n_with = names_with.len();

    let graph_without = make_graph(false);
    let compiled_without = graph_without.compile().unwrap();
    let names_without: Vec<&str> = compiled_without
        .pass_order
        .iter()
        .map(|id| graph_without.passes[id.0 as usize].name.as_str())
        .collect();
    assert!(
        !names_without.contains(&"bloom_downsample"),
        "bloom_downsample must be eliminated when its output is not consumed"
    );
    assert_eq!(names_without.len(), n_with - 1, "exactly one pass should be eliminated");
}

#[test]
fn full_spec_graph_compiles() {
    let mut graph = RhiRenderGraph::new(1920, 1080);

    graph.add_pass("shadow_csm_0", |b| {
        b.write_depth("shadow_atlas", acacia_rhi::TextureFormat::Depth32Float);
    });
    graph.add_pass("gbuffer", |b| {
        b.write_color("albedo", acacia_rhi::TextureFormat::Rgba8Unorm);
        b.write_color("normal", acacia_rhi::TextureFormat::Rgba16Float);
        b.write_depth("depth", acacia_rhi::TextureFormat::Depth32Float);
    });
    graph.add_compute_pass("light_cluster", |b| {
        b.read("depth");
        b.write_buffer("light_clusters", acacia_rhi::BufferUsages::STORAGE, 65536);
    });
    graph.add_pass("lighting", |b| {
        b.read("albedo");
        b.read("normal");
        b.read("depth");
        b.read("shadow_atlas");
        b.read_buffer("light_clusters");
        b.write_color("hdr", acacia_rhi::TextureFormat::Rgba16Float);
    });
    graph.add_pass("bloom_downsample", |b| {
        b.read("hdr");
        b.write_color_scaled("bloom_result", acacia_rhi::TextureFormat::Rgba16Float, 0.5);
    });
    graph.add_pass("tonemap", |b| {
        b.read("hdr");
        b.read("bloom_result");
        b.write_color("ldr", acacia_rhi::TextureFormat::Rgba8UnormSrgb);
    });
    graph.import_texture("swapchain", GpuTextureId::PLACEHOLDER);
    graph.add_pass("composite", |b| {
        b.read("ldr");
        b.write_to("swapchain");
    });
    graph.set_output("swapchain");

    let compiled = graph.compile().unwrap();
    let names: Vec<&str> = compiled
        .pass_order
        .iter()
        .map(|id| graph.passes[id.0 as usize].name.as_str())
        .collect();

    assert!(names.contains(&"shadow_csm_0"));

    // gbuffer must come before lighting and light_cluster
    let gbuffer_idx = names.iter().position(|n| *n == "gbuffer").unwrap();
    let lighting_idx = names.iter().position(|n| *n == "lighting").unwrap();
    let cluster_idx = names.iter().position(|n| *n == "light_cluster").unwrap();
    assert!(gbuffer_idx < lighting_idx);
    assert!(gbuffer_idx < cluster_idx);

    // bloom_downsample before tonemap
    let bloom_idx = names.iter().position(|n| *n == "bloom_downsample").unwrap();
    let tonemap_idx = names.iter().position(|n| *n == "tonemap").unwrap();
    assert!(bloom_idx < tonemap_idx);

    // composite must be last
    assert_eq!(*names.last().unwrap(), "composite");
}

// --- Overdraw chain tests ---

#[test]
fn overdraw_chain_all_writers_survive() {
    let mut graph = RhiRenderGraph::new(1920, 1080);
    graph.add_pass("unlit_forward", |b| {
        b.write_color("ldr", acacia_rhi::TextureFormat::Rgba8UnormSrgb);
    });
    graph.add_pass("tonemap", |b| {
        b.write_color("ldr", acacia_rhi::TextureFormat::Rgba8UnormSrgb);
    });
    graph.add_pass("editor_grid", |b| {
        b.write_color("ldr", acacia_rhi::TextureFormat::Rgba8UnormSrgb);
    });
    graph.import_texture("swap", GpuTextureId::PLACEHOLDER);
    graph.add_pass("composite", |b| {
        b.read("ldr");
        b.write_to("swap");
    });
    graph.set_output("swap");

    let compiled = graph.compile().unwrap();
    let names: Vec<&str> = compiled
        .pass_order
        .iter()
        .map(|id| graph.passes[id.0 as usize].name.as_str())
        .collect();
    assert!(names.contains(&"unlit_forward"));
    assert!(names.contains(&"tonemap"));
    assert!(names.contains(&"editor_grid"));
    assert!(names.contains(&"composite"));
    assert_eq!(compiled.pass_order.len(), 4);
}

#[test]
fn overdraw_chain_topological_order() {
    let mut graph = RhiRenderGraph::new(1920, 1080);
    graph.add_pass("first", |b| {
        b.write_color("target", acacia_rhi::TextureFormat::Rgba8UnormSrgb);
    });
    graph.add_pass("second", |b| {
        b.write_color("target", acacia_rhi::TextureFormat::Rgba8UnormSrgb);
    });
    graph.add_pass("third", |b| {
        b.write_color("target", acacia_rhi::TextureFormat::Rgba8UnormSrgb);
    });
    graph.import_texture("swap", GpuTextureId::PLACEHOLDER);
    graph.add_pass("output", |b| {
        b.read("target");
        b.write_to("swap");
    });
    graph.set_output("swap");

    let compiled = graph.compile().unwrap();
    let names: Vec<&str> = compiled
        .pass_order
        .iter()
        .map(|id| graph.passes[id.0 as usize].name.as_str())
        .collect();
    assert_eq!(names, vec!["first", "second", "third", "output"]);
}

mod side_effects;
mod strict;

mod frame_scoped;

mod cache;
mod kept;
