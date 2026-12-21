use crate::compile::CompiledGraph;
use crate::graph::RhiRenderGraph;

/// Export the full graph (all passes) as a DOT-format string for visualization.
pub fn to_dot(graph: &RhiRenderGraph) -> String {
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
pub fn compiled_to_dot(graph: &RhiRenderGraph, compiled: &CompiledGraph) -> String {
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
pub fn pass_names(graph: &RhiRenderGraph) -> Vec<&str> {
    graph.passes.iter().map(|p| p.name.as_str()).collect()
}

/// Get the names of live passes in compiled execution order.
pub fn compiled_pass_names<'a>(graph: &'a RhiRenderGraph, compiled: &'a CompiledGraph) -> Vec<&'a str> {
    compiled
        .pass_order
        .iter()
        .map(|id| graph.passes[id.0 as usize].name.as_str())
        .collect()
}

#[cfg(test)]
#[path = "tests/debug/mod.rs"]
mod tests;
