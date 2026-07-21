use crate::compile::CompiledGraph;
use crate::graph::RenderGraph;

/// Export the full graph (all passes) as a DOT-format string for visualization.
pub fn to_dot(graph: &RenderGraph) -> String {
    let mut dot = String::from("digraph render_graph {\n    rankdir=LR;\n");

    for (i, pass) in graph.passes.iter().enumerate() {
        dot.push_str(&format!("    p{i} [label=\"{}\"];\n", pass.name));
    }

    for resource in &graph.resources {
        if let Some(writer) = resource.writer {
            for reader in &resource.readers {
                dot.push_str(&format!(
                    "    p{} -> p{} [label=\"{}\"];\n",
                    writer.0, reader.0, resource.name
                ));
            }
        }
    }

    dot.push_str("}\n");
    dot
}

/// Export the compiled graph (live passes only) as a DOT-format string.
pub fn compiled_to_dot(graph: &RenderGraph, compiled: &CompiledGraph) -> String {
    let mut dot = String::from("digraph compiled_graph {\n    rankdir=LR;\n");

    for &pass_id in &compiled.pass_order {
        let pass = &graph.passes[pass_id.0 as usize];
        dot.push_str(&format!("    p{} [label=\"{}\"];\n", pass_id.0, pass.name));
    }

    for resource in &graph.resources {
        if let Some(writer) = resource.writer {
            if !compiled.live_passes.contains(&writer) {
                continue;
            }
            for reader in &resource.readers {
                if compiled.live_passes.contains(reader) {
                    dot.push_str(&format!(
                        "    p{} -> p{} [label=\"{}\"];\n",
                        writer.0, reader.0, resource.name
                    ));
                }
            }
        }
    }

    dot.push_str("}\n");
    dot
}

/// Get the names of all passes in the graph.
pub fn pass_names(graph: &RenderGraph) -> Vec<&str> {
    graph.passes.iter().map(|p| p.name.as_str()).collect()
}

/// Get the names of live passes in compiled execution order.
pub fn compiled_pass_names<'a>(
    graph: &'a RenderGraph,
    compiled: &'a CompiledGraph,
) -> Vec<&'a str> {
    compiled
        .pass_order
        .iter()
        .map(|id| graph.passes[id.0 as usize].name.as_str())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::RenderGraphError;
    use acacia_gpu::TextureHandle;

    fn test_graph() -> RenderGraph {
        let mut graph = RenderGraph::new(1920, 1080);
        graph.add_pass("gbuffer", |b| {
            b.write_color("albedo", acacia_gpu::TextureFormat::Rgba8Unorm);
        });
        graph.add_pass("lighting", |b| {
            b.read("albedo");
            b.write_color("hdr", acacia_gpu::TextureFormat::Rgba16Float);
        });
        graph.import_texture("swap", TextureHandle::PLACEHOLDER);
        graph.add_pass("composite", |b| {
            b.read("hdr");
            b.write_to("swap");
        });
        graph.set_output("swap");
        graph
    }

    #[test]
    fn to_dot_contains_pass_names() {
        let graph = test_graph();
        let dot = to_dot(&graph);
        assert!(dot.contains("gbuffer"));
        assert!(dot.contains("lighting"));
        assert!(dot.contains("composite"));
        assert!(dot.contains("digraph"));
    }

    #[test]
    fn compile_rejects_orphan_before_compiled_dot_export() {
        let mut graph = RenderGraph::new(1920, 1080);
        graph.add_pass("live", |b| {
            b.write_color("color", acacia_gpu::TextureFormat::Rgba8Unorm);
        });
        graph.add_pass("dead", |b| {
            b.write_color("unused", acacia_gpu::TextureFormat::Rgba8Unorm);
        });
        graph.import_texture("swap", TextureHandle::PLACEHOLDER);
        graph.add_pass("out", |b| {
            b.read("color");
            b.write_to("swap");
        });
        graph.set_output("swap");

        assert!(matches!(
            graph.compile(),
            Err(RenderGraphError::OrphanWriter { pass, resource })
                if pass == "dead" && resource == "unused"
        ));
    }

    #[test]
    fn pass_names_returns_all() {
        let graph = test_graph();
        let names = pass_names(&graph);
        assert_eq!(names, vec!["gbuffer", "lighting", "composite"]);
    }

    #[test]
    fn compile_rejects_orphan_before_compiled_pass_names() {
        let mut graph = RenderGraph::new(1920, 1080);
        graph.add_pass("alive", |b| {
            b.write_color("color", acacia_gpu::TextureFormat::Rgba8Unorm);
        });
        graph.add_pass("dead_pass", |b| {
            b.write_color("no_one_reads", acacia_gpu::TextureFormat::Rgba8Unorm);
        });
        graph.import_texture("swap", TextureHandle::PLACEHOLDER);
        graph.add_pass("final_pass", |b| {
            b.read("color");
            b.write_to("swap");
        });
        graph.set_output("swap");

        assert!(matches!(
            graph.compile(),
            Err(RenderGraphError::OrphanWriter { pass, resource })
                if pass == "dead_pass" && resource == "no_one_reads"
        ));
    }
}
