use std::collections::{HashMap, HashSet, VecDeque};

use crate::error::RenderGraphError;
use crate::graph::RenderGraph;
use crate::pass::PassId;
use crate::resource::{VirtualResourceDesc, VirtualResourceId};

/// Result of compiling a render graph: topologically sorted pass order,
/// live pass set (after dead pass elimination), and resource lifetimes.
pub struct CompiledGraph {
    /// Passes in execution order (topologically sorted, dead passes removed).
    pub pass_order: Vec<PassId>,
    /// Set of passes that survived dead pass elimination.
    pub live_passes: HashSet<PassId>,
    /// Lifetime of each live resource (indices into `pass_order`).
    pub resource_lifetimes: HashMap<VirtualResourceId, ResourceLifetime>,
}

/// The range of pass_order indices during which a resource is alive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResourceLifetime {
    /// Index in pass_order where the resource is first written.
    pub first_use: usize,
    /// Index in pass_order where the resource is last read.
    pub last_use: usize,
}

impl RenderGraph {
    /// Compile the graph: topological sort, dead pass elimination, resource lifetimes.
    pub fn compile(&self) -> Result<CompiledGraph, RenderGraphError> {
        let output = self.output.ok_or(RenderGraphError::NoOutput)?;

        // Step 1: Build adjacency (writer -> reader edges) and in-degree counts
        let pass_count = self.passes.len();
        let mut adjacency: Vec<Vec<usize>> = vec![Vec::new(); pass_count];
        let mut in_degree: Vec<u32> = vec![0; pass_count];

        // a) Chain edges between consecutive writers of the same resource
        for resource in &self.resources {
            for pair in resource.writers.windows(2) {
                let (prev, next) = (pair[0], pair[1]);
                adjacency[prev.0 as usize].push(next.0 as usize);
                in_degree[next.0 as usize] += 1;
            }
        }

        // b) Latest prior writer-to-reader edges for explicit reads.
        //
        // Resources can be written more than once for overdraw-style output
        // chains. A pass that reads an imported target before a later writer
        // must not depend on that later writer, or the writer chain and read
        // edge form a false cycle.
        for resource in &self.resources {
            for &reader in &resource.readers {
                let reader_index = reader.0 as usize;
                if let Some(&writer) = resource
                    .writers
                    .iter()
                    .rev()
                    .find(|writer| writer.0 as usize != reader_index && writer.0 < reader.0)
                {
                    adjacency[writer.0 as usize].push(reader_index);
                    in_degree[reader_index] += 1;
                }
            }
        }

        // Step 2: Kahn's algorithm for topological sort
        let topo_order = topological_sort(&adjacency, &in_degree, pass_count)?;

        // Step 3: Dead pass elimination -- BFS backward from output
        let live_passes = dead_pass_elimination(self, output);

        // Step 3.5: Validate all resources read by live passes have writers or are imported
        for &pass_id in &live_passes {
            let pass = &self.passes[pass_id.0 as usize];
            for res_id in pass.all_reads() {
                let resource = &self.resources[res_id.0 as usize];
                if resource.writer.is_none()
                    && !matches!(resource.desc, VirtualResourceDesc::ImportedTexture { .. })
                {
                    return Err(RenderGraphError::ResourceNotWritten(resource.name.clone()));
                }
            }
        }

        // Step 4: Filter topo order to live passes only
        let pass_order: Vec<PassId> = topo_order
            .into_iter()
            .filter(|id| live_passes.contains(id))
            .collect();

        // Step 5: Compute resource lifetimes
        let resource_lifetimes = compute_resource_lifetimes(self, &pass_order);

        Ok(CompiledGraph {
            pass_order,
            live_passes,
            resource_lifetimes,
        })
    }
}

/// Kahn's algorithm: returns passes in topological order.
fn topological_sort(
    adjacency: &[Vec<usize>],
    in_degree: &[u32],
    pass_count: usize,
) -> Result<Vec<PassId>, RenderGraphError> {
    let mut in_degree = in_degree.to_vec();
    let mut queue = VecDeque::new();
    let mut order = Vec::with_capacity(pass_count);

    for (i, &deg) in in_degree.iter().enumerate() {
        if deg == 0 {
            queue.push_back(i);
        }
    }

    while let Some(node) = queue.pop_front() {
        order.push(PassId(node as u32));
        for &neighbor in &adjacency[node] {
            in_degree[neighbor] -= 1;
            if in_degree[neighbor] == 0 {
                queue.push_back(neighbor);
            }
        }
    }

    if order.len() != pass_count {
        return Err(RenderGraphError::CyclicDependency);
    }

    Ok(order)
}

/// BFS backward from the output resource to find all live passes.
fn dead_pass_elimination(graph: &RenderGraph, output: VirtualResourceId) -> HashSet<PassId> {
    let mut live = HashSet::new();
    let mut queue = VecDeque::new();

    // Seed: ALL writers of the output resource (overdraw chains need every writer)
    for &writer in &graph.resources[output.0 as usize].writers {
        if live.insert(writer) {
            queue.push_back(writer);
        }
    }

    // Also mark passes that read the output (for imported resources written by external code)
    for &reader in &graph.resources[output.0 as usize].readers {
        if live.insert(reader) {
            queue.push_back(reader);
        }
    }

    while let Some(pass_id) = queue.pop_front() {
        let pass = &graph.passes[pass_id.0 as usize];
        // For each resource this pass reads, mark ALL writers as live
        for res_id in pass.all_reads() {
            let resource = &graph.resources[res_id.0 as usize];
            for &writer in &resource.writers {
                if live.insert(writer) {
                    queue.push_back(writer);
                }
            }
        }
    }

    live
}

/// Compute resource lifetimes as indices into the (pruned) pass_order.
fn compute_resource_lifetimes(
    graph: &RenderGraph,
    pass_order: &[PassId],
) -> HashMap<VirtualResourceId, ResourceLifetime> {
    // Build a reverse lookup: PassId -> index in pass_order
    let pass_index: HashMap<PassId, usize> = pass_order
        .iter()
        .enumerate()
        .map(|(i, &pid)| (pid, i))
        .collect();

    let mut lifetimes = HashMap::new();

    for (res_idx, resource) in graph.resources.iter().enumerate() {
        let res_id = VirtualResourceId(res_idx as u32);

        let writer_idx = resource
            .writer
            .and_then(|pid| pass_index.get(&pid).copied());

        let max_reader_idx = resource
            .readers
            .iter()
            .filter_map(|pid| pass_index.get(pid).copied())
            .max();

        // Only track lifetimes for resources used by live passes
        match (writer_idx, max_reader_idx) {
            (Some(first), Some(last)) => {
                lifetimes.insert(
                    res_id,
                    ResourceLifetime {
                        first_use: first,
                        last_use: last,
                    },
                );
            }
            (Some(first), None) => {
                // Written but never read (e.g., the output resource)
                lifetimes.insert(
                    res_id,
                    ResourceLifetime {
                        first_use: first,
                        last_use: first,
                    },
                );
            }
            (None, Some(last)) => {
                // Imported resource read by live passes
                lifetimes.insert(
                    res_id,
                    ResourceLifetime {
                        first_use: 0,
                        last_use: last,
                    },
                );
            }
            (None, None) => {
                // Dead resource, no lifetime
            }
        }
    }

    lifetimes
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_gpu::TextureHandle;

    fn simple_chain() -> RenderGraph {
        let mut graph = RenderGraph::new(1920, 1080);
        graph.add_pass("a", |b| {
            b.write_color("color", wgpu::TextureFormat::Rgba8Unorm);
        });
        graph.add_pass("b", |b| {
            b.read("color");
            b.write_color("hdr", wgpu::TextureFormat::Rgba16Float);
        });
        graph.import_texture("swap", TextureHandle::PLACEHOLDER);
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
    fn diamond_dag() {
        let mut graph = RenderGraph::new(1920, 1080);
        // A writes color and depth
        graph.add_pass("a", |b| {
            b.write_color("color", wgpu::TextureFormat::Rgba8Unorm);
            b.write_depth("depth", wgpu::TextureFormat::Depth32Float);
        });
        // B reads color
        graph.add_pass("b", |b| {
            b.read("color");
            b.write_color("b_out", wgpu::TextureFormat::Rgba16Float);
        });
        // C reads depth
        graph.add_pass("c", |b| {
            b.read("depth");
            b.write_color("c_out", wgpu::TextureFormat::Rgba16Float);
        });
        // D reads both B and C outputs
        graph.import_texture("swap", TextureHandle::PLACEHOLDER);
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
        let mut graph = RenderGraph::new(1920, 1080);
        graph.import_texture("swap", TextureHandle::PLACEHOLDER);
        graph.add_pass("only", |b| {
            b.write_to("swap");
        });
        graph.set_output("swap");

        let compiled = graph.compile().unwrap();
        assert_eq!(compiled.pass_order.len(), 1);
    }

    #[test]
    fn multiple_independent_passes() {
        let mut graph = RenderGraph::new(1920, 1080);
        graph.add_pass("a", |b| {
            b.write_color("a_out", wgpu::TextureFormat::Rgba8Unorm);
        });
        graph.add_pass("b", |b| {
            b.write_color("b_out", wgpu::TextureFormat::Rgba8Unorm);
        });
        graph.import_texture("swap", TextureHandle::PLACEHOLDER);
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
    }

    #[test]
    fn imported_resource_no_writer_edge() {
        let mut graph = RenderGraph::new(1920, 1080);
        graph.import_texture("shadow_atlas", TextureHandle::PLACEHOLDER);
        graph.add_pass("lighting", |b| {
            b.read("shadow_atlas");
            b.write_color("hdr", wgpu::TextureFormat::Rgba16Float);
        });
        graph.import_texture("swap", TextureHandle::PLACEHOLDER);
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
        let graph = RenderGraph::new(1920, 1080);
        let result = graph.compile();
        assert!(matches!(result, Err(RenderGraphError::NoOutput)));
    }

    // --- Dead pass elimination tests ---

    #[test]
    fn unused_pass_eliminated() {
        let mut graph = RenderGraph::new(1920, 1080);
        graph.add_pass("used", |b| {
            b.write_color("color", wgpu::TextureFormat::Rgba8Unorm);
        });
        graph.add_pass("unused", |b| {
            b.write_color("nobody_reads_this", wgpu::TextureFormat::Rgba8Unorm);
        });
        graph.import_texture("swap", TextureHandle::PLACEHOLDER);
        graph.add_pass("composite", |b| {
            b.read("color");
            b.write_to("swap");
        });
        graph.set_output("swap");

        let compiled = graph.compile().unwrap();
        let names: Vec<&str> = compiled
            .pass_order
            .iter()
            .map(|id| graph.passes[id.0 as usize].name.as_str())
            .collect();
        assert!(!names.contains(&"unused"));
        assert_eq!(compiled.pass_order.len(), 2);
    }

    #[test]
    fn transitive_elimination() {
        let mut graph = RenderGraph::new(1920, 1080);
        // A chain of passes: a -> b -> c, but only c writes to output
        // d -> e is an unrelated chain that should be eliminated
        graph.add_pass("a", |b| {
            b.write_color("a_out", wgpu::TextureFormat::Rgba8Unorm);
        });
        graph.add_pass("b", |b| {
            b.read("a_out");
            b.write_color("b_out", wgpu::TextureFormat::Rgba16Float);
        });
        graph.import_texture("swap", TextureHandle::PLACEHOLDER);
        graph.add_pass("c", |b| {
            b.read("b_out");
            b.write_to("swap");
        });
        // Unrelated chain
        graph.add_pass("d", |b| {
            b.write_color("d_out", wgpu::TextureFormat::Rgba8Unorm);
        });
        graph.add_pass("e", |b| {
            b.read("d_out");
            b.write_color("e_out", wgpu::TextureFormat::Rgba8Unorm);
        });
        graph.set_output("swap");

        let compiled = graph.compile().unwrap();
        let names: Vec<&str> = compiled
            .pass_order
            .iter()
            .map(|id| graph.passes[id.0 as usize].name.as_str())
            .collect();
        assert_eq!(names, vec!["a", "b", "c"]);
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
        let mut graph = RenderGraph::new(1920, 1080);
        graph.import_texture("shadow_atlas", TextureHandle::PLACEHOLDER);
        graph.add_pass("lighting", |b| {
            b.read("shadow_atlas");
            b.write_color("hdr", wgpu::TextureFormat::Rgba16Float);
        });
        graph.import_texture("swap", TextureHandle::PLACEHOLDER);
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
    fn removing_bloom_eliminates_bloom_downsample() {
        let mut graph = RenderGraph::new(1920, 1080);
        graph.add_pass("gbuffer", |b| {
            b.write_color("albedo", wgpu::TextureFormat::Rgba8Unorm);
        });
        graph.add_pass("lighting", |b| {
            b.read("albedo");
            b.write_color("hdr", wgpu::TextureFormat::Rgba16Float);
        });
        // Bloom writes bloom_result but nothing reads it
        graph.add_pass("bloom_downsample", |b| {
            b.read("hdr");
            b.write_color_scaled("bloom_result", wgpu::TextureFormat::Rgba16Float, 0.5);
        });
        // Tonemap only reads hdr, not bloom_result
        graph.import_texture("swap", TextureHandle::PLACEHOLDER);
        graph.add_pass("tonemap", |b| {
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
        assert!(!names.contains(&"bloom_downsample"));
        assert_eq!(names, vec!["gbuffer", "lighting", "tonemap"]);
    }

    /// Resource R is acquired at pass1 (first_use=0) and released after pass2
    /// (last_use=1). Pass3 does not use R, so last_use must be strictly less
    /// than pass3's index in the compiled order (2). This verifies that dead
    /// resource memory can be aliased by subsequent passes.
    #[test]
    fn resource_lifetime_acquire_release_order() {
        let mut graph = RenderGraph::new(1920, 1080);

        graph.add_pass("pass1", |b| {
            b.write_color("R", wgpu::TextureFormat::Rgba8Unorm);
        });
        graph.add_pass("pass2", |b| {
            b.read("R");
            b.write_color("intermediate", wgpu::TextureFormat::Rgba16Float);
        });
        graph.import_texture("swapchain", TextureHandle::PLACEHOLDER);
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
        assert_eq!(
            names,
            vec!["pass1", "pass2", "pass3"],
            "unexpected pass order"
        );

        let pass1_idx = names.iter().position(|&n| n == "pass1").unwrap();
        let pass2_idx = names.iter().position(|&n| n == "pass2").unwrap();
        let pass3_idx = names.iter().position(|&n| n == "pass3").unwrap();

        let r_id = graph.resource_names["R"];
        let lifetime = compiled.resource_lifetimes[&r_id];

        assert_eq!(lifetime.first_use, pass1_idx, "R must be acquired at pass1");
        assert_eq!(
            lifetime.last_use, pass2_idx,
            "R must be released after pass2"
        );
        assert!(
            lifetime.last_use < pass3_idx,
            "R must not be held through pass3 (last_use={}, pass3_idx={})",
            lifetime.last_use,
            pass3_idx,
        );
    }

    /// An "optional" bloom_downsample pass is live when tonemap reads its output,
    /// and is dead-eliminated when tonemap does not consume bloom_result.
    /// Compiling with bloom enabled must produce N passes; without bloom, N-1.
    #[test]
    fn conditional_pass_exclusion() {
        let make_graph = |include_bloom: bool| -> RenderGraph {
            let mut graph = RenderGraph::new(1920, 1080);
            graph.add_pass("gbuffer", |b| {
                b.write_color("albedo", wgpu::TextureFormat::Rgba8Unorm);
            });
            graph.add_pass("lighting", |b| {
                b.read("albedo");
                b.write_color("hdr", wgpu::TextureFormat::Rgba16Float);
            });
            graph.add_pass("bloom_downsample", |b| {
                b.read("hdr");
                b.write_color_scaled("bloom_result", wgpu::TextureFormat::Rgba16Float, 0.5);
            });
            graph.import_texture("swapchain", TextureHandle::PLACEHOLDER);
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
        assert_eq!(
            names_without.len(),
            n_with - 1,
            "exactly one pass should be eliminated"
        );
    }

    #[test]
    fn full_spec_graph_compiles() {
        let mut graph = RenderGraph::new(1920, 1080);

        graph.import_texture("shadow_atlas", TextureHandle::PLACEHOLDER);
        graph.add_pass("shadow_csm_0", |b| {
            b.write_depth("shadow_depth", wgpu::TextureFormat::Depth32Float);
        });
        graph.add_pass("gbuffer", |b| {
            b.write_color("albedo", wgpu::TextureFormat::Rgba8Unorm);
            b.write_color("normal", wgpu::TextureFormat::Rgba16Float);
            b.write_depth("depth", wgpu::TextureFormat::Depth32Float);
        });
        graph.add_compute_pass("light_cluster", |b| {
            b.read("depth");
            b.write_buffer("light_clusters", wgpu::BufferUsages::STORAGE, 65536);
        });
        graph.add_pass("lighting", |b| {
            b.read("albedo");
            b.read("normal");
            b.read("depth");
            b.read("shadow_atlas");
            b.read_buffer("light_clusters");
            b.write_color("hdr", wgpu::TextureFormat::Rgba16Float);
        });
        graph.add_pass("bloom_downsample", |b| {
            b.read("hdr");
            b.write_color_scaled("bloom_result", wgpu::TextureFormat::Rgba16Float, 0.5);
        });
        graph.add_pass("tonemap", |b| {
            b.read("hdr");
            b.read("bloom_result");
            b.write_color("ldr", wgpu::TextureFormat::Rgba8UnormSrgb);
        });
        graph.import_texture("swapchain", TextureHandle::PLACEHOLDER);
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

        // shadow_csm_0 should be eliminated (nothing reads shadow_depth)
        assert!(!names.contains(&"shadow_csm_0"));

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
        let mut graph = RenderGraph::new(1920, 1080);
        graph.add_pass("unlit_forward", |b| {
            b.write_color("ldr", wgpu::TextureFormat::Rgba8UnormSrgb);
        });
        graph.add_pass("tonemap", |b| {
            b.write_color("ldr", wgpu::TextureFormat::Rgba8UnormSrgb);
        });
        graph.add_pass("editor_grid", |b| {
            b.write_color("ldr", wgpu::TextureFormat::Rgba8UnormSrgb);
        });
        graph.import_texture("swap", TextureHandle::PLACEHOLDER);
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
        let mut graph = RenderGraph::new(1920, 1080);
        graph.add_pass("first", |b| {
            b.write_color("target", wgpu::TextureFormat::Rgba8UnormSrgb);
        });
        graph.add_pass("second", |b| {
            b.write_color("target", wgpu::TextureFormat::Rgba8UnormSrgb);
        });
        graph.add_pass("third", |b| {
            b.write_color("target", wgpu::TextureFormat::Rgba8UnormSrgb);
        });
        graph.import_texture("swap", TextureHandle::PLACEHOLDER);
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

    #[test]
    fn overdraw_mixed_with_dead_pass() {
        let mut graph = RenderGraph::new(1920, 1080);
        graph.add_pass("base", |b| {
            b.write_color("ldr", wgpu::TextureFormat::Rgba8UnormSrgb);
        });
        graph.add_pass("overlay", |b| {
            b.write_color("ldr", wgpu::TextureFormat::Rgba8UnormSrgb);
        });
        graph.add_pass("dead", |b| {
            b.write_color("unused", wgpu::TextureFormat::Rgba8Unorm);
        });
        graph.import_texture("swap", TextureHandle::PLACEHOLDER);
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
        assert!(names.contains(&"base"));
        assert!(names.contains(&"overlay"));
        assert!(names.contains(&"composite"));
        assert!(!names.contains(&"dead"));
        assert_eq!(compiled.pass_order.len(), 3);
    }
}
